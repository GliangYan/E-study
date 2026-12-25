"""Prometheus metrics. Each application instance gets its own registry, so
tests can create as many apps as they like."""

from __future__ import annotations

import time
from collections.abc import Awaitable, Callable, Iterator
from dataclasses import dataclass
from typing import Any

import psutil
from prometheus_client import CollectorRegistry, Counter, Histogram, generate_latest
from prometheus_client.metrics_core import GaugeMetricFamily
from prometheus_client.openmetrics.exposition import CONTENT_TYPE_LATEST
from starlette.responses import Response

from app.core.request_id import Message, Receive, Scope, Send


@dataclass(frozen=True)
class Metrics:
    registry: CollectorRegistry
    requests: Counter
    latency: Histogram


def create_metrics() -> Metrics:
    registry = CollectorRegistry(auto_describe=True)
    registry.register(ProcessMetricsCollector())
    requests = Counter(
        "ai_requests_total",
        "Number of HTTP requests handled, by method, route pattern and status code",
        ["method", "route", "status"],
        registry=registry,
    )
    latency = Histogram(
        "ai_request_duration_seconds",
        "Time spent handling an HTTP request",
        ["method", "route"],
        registry=registry,
    )
    return Metrics(registry=registry, requests=requests, latency=latency)


def render(metrics: Metrics) -> Response:
    return Response(content=generate_latest(metrics.registry), media_type=CONTENT_TYPE_LATEST)


class MetricsMiddleware:
    def __init__(self, app: Callable[..., Awaitable[Any]], metrics: Metrics) -> None:
        self.app = app
        self.metrics = metrics

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        method = str(scope.get("method", ""))
        started = time.perf_counter()
        status = {"code": 0}

        async def send_wrapper(message: Message) -> None:
            if message["type"] == "http.response.start":
                status["code"] = message["status"]
            await send(message)

        try:
            await self.app(scope, receive, send_wrapper)
        finally:
            # Label by the route pattern ("/internal/v1/ping"), never by the
            # concrete path: otherwise every distinct ID becomes a time series.
            # Starlette fills `scope["route"]` while routing.
            route = getattr(scope.get("route"), "path", "unmatched")
            code = str(status["code"])
            self.metrics.requests.labels(method=method, route=route, status=code).inc()
            self.metrics.latency.labels(method=method, route=route).observe(
                time.perf_counter() - started
            )


_PROCESS_METRICS = {
    "process_cpu_seconds_total": "Total CPU time (user and system) spent by the process",
    "process_resident_memory_bytes": "Resident memory size of the process in bytes",
    "process_virtual_memory_bytes": "Virtual memory size of the process in bytes",
    "process_threads": "Number of threads in the process",
    "process_open_fds": "Number of file descriptors open by the process",
    "process_start_time_seconds": "Start time of the process since the epoch in seconds",
}


class ProcessMetricsCollector:
    """Process statistics read through psutil.

    The Prometheus client's own process collector produces nothing on macOS,
    which is where this service is developed; this one works everywhere.
    """

    def collect(self) -> Iterator[GaugeMetricFamily]:
        process = psutil.Process()
        with process.oneshot():
            cpu = process.cpu_times()
            memory = process.memory_info()
            values: dict[str, float] = {
                "process_cpu_seconds_total": cpu.user + cpu.system,
                "process_resident_memory_bytes": memory.rss,
                "process_virtual_memory_bytes": memory.vms,
                "process_threads": process.num_threads(),
                "process_start_time_seconds": process.create_time(),
            }
            try:
                values["process_open_fds"] = len(process.open_files())
            except psutil.Error:
                # Some file types cannot be inspected on every platform; the
                # rest of the sample is still worth having.
                values.pop("process_open_fds", None)
        for name, value in values.items():
            yield GaugeMetricFamily(name, _PROCESS_METRICS[name], value=value)
