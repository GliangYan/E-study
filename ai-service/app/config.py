"""Configuration: where settings come from and what counts as valid.

Values come from the environment and from the repository's ``.env`` (found by
walking up from the current directory). Environment variables always win.

Like the Rust backend, validation reports **every** problem at once instead of
failing one restart at a time.
"""

from __future__ import annotations

import os
import re
from pathlib import Path
from typing import Literal

from pydantic import (
    AliasChoices,
    Field,
    SecretStr,
    ValidationError,
    field_validator,
    model_validator,
)
from pydantic_settings import BaseSettings, SettingsConfigDict

ENV_PREFIX = "AI_"

# The internal token is shared with the Rust backend, which names it this way.
INTERNAL_TOKEN_VARIABLE = "ESTUDY_AI__INTERNAL_TOKEN"

TOKEN_MIN_LEN = 32
_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "localhost", "::1"})
_LOG_LEVELS = frozenset({"DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"})


class SettingsError(Exception):
    """The settings break one or more rules. ``problems`` lists all of them."""

    def __init__(self, problems: list[tuple[str, str]]) -> None:
        self.problems = problems
        lines = "\n".join(f"  - {key}: {reason}" for key, reason in problems)
        super().__init__(f"配置不合法：\n{lines}" if lines else "配置不合法")


def is_placeholder_secret(value: str) -> bool:
    """True when the value is an obvious stand-in for a real secret."""
    normalized = re.sub(r"[^a-zA-Z0-9]", "", value).lower()
    if not normalized or normalized.startswith("your"):
        return True
    markers = ("changeme", "changeit", "placeholder", "todo", "generate")
    return any(marker in normalized for marker in markers) or normalized in {
        "secret",
        "password",
        "example",
        "test",
    }


def _find_dotenv() -> Path | None:
    explicit = os.environ.get("ESTUDY_ENV_FILE")
    if explicit:
        return Path(explicit)
    for directory in [Path.cwd(), *Path.cwd().parents]:
        candidate = directory / ".env"
        if candidate.is_file():
            return candidate
    return None


class Settings(BaseSettings):
    """Everything the service needs to run. Secrets are never printed."""

    model_config = SettingsConfigDict(
        env_prefix=ENV_PREFIX,
        env_file=None,  # resolved in `load`, see `_find_dotenv`
        # Accept both the field name and the environment-style alias.
        populate_by_name=True,
        extra="ignore",
        frozen=True,
    )

    app_name: str = "estudy-ai-service"
    env: Literal["development", "test", "production"] = "development"

    # The service holds the model API keys, so it must not be reachable from
    # the network: only loopback is accepted.
    host: str = "127.0.0.1"
    port: int = 8001

    log_level: str = "INFO"
    log_format: Literal["json", "console"] = "json"

    internal_token: SecretStr = Field(
        validation_alias=AliasChoices(INTERNAL_TOKEN_VARIABLE, "AI_INTERNAL_TOKEN")
    )

    # ---- The large language model: who writes the dialogues. -----------------
    # `openai`: any OpenAI-compatible service — by default Aliyun Bailian's
    # compatible mode. `ollama`: the local one. `scripted`: only the demos.
    # With `openai` and no key, the demos answer: the service starts and can be
    # tried out before any key exists, and the answer says it is a demo.
    llm_provider: Literal["openai", "ollama", "scripted"] = "openai"
    llm_base_url: str = "https://dashscope.aliyuncs.com/compatible-mode/v1"
    llm_api_key: SecretStr | None = None
    llm_model: str = "qwen3.7-flash"
    llm_timeout_seconds: float = 90.0
    db_host: str = Field(default="127.0.0.1", validation_alias="ESTUDY_DATABASE__HOST")
    db_port: int = Field(default=3307, validation_alias="ESTUDY_DATABASE__PORT")
    local_data_dir: Path | None = Field(default=None, validation_alias="ESTUDY_DATA_DIR")
    local_mysql_port: int = Field(default=3307, validation_alias="ESTUDY_MYSQL_PORT")
    db_name: str = Field(default="estudy", validation_alias="ESTUDY_DATABASE__NAME")
    db_user: str = Field(default="estudy_app", validation_alias="ESTUDY_DATABASE__USER")
    db_password: SecretStr = Field(
        default=SecretStr(""), validation_alias="ESTUDY_DATABASE__PASSWORD"
    )

    # ---- Aliyun Bailian's own API: illustrations and speech. ----------------
    # Left empty while the dialogue model is Bailian's too: the dialogue's key
    # is then used (see `media_key`). It is filled in only when the dialogue
    # has moved to another provider.
    dashscope_base_url: str = "https://dashscope.aliyuncs.com/api/v1"
    dashscope_api_key: SecretStr | None = None
    image_provider: Literal["dashscope", "none"] = "dashscope"
    image_model: str = "z-image-turbo"
    image_timeout_seconds: float = 60.0
    tts_provider: Literal["dashscope", "none"] = "dashscope"
    tts_model: str = "qwen3-tts-flash"
    # One voice for whoever the player talks to — a woman's or a man's, by
    # the gender the scene gave them — and another for the player's own lines.
    # Names are the provider's; its list is at
    # https://help.aliyun.com/zh/model-studio/qwen-tts-voice-list
    tts_voice_other_female: str = Field(default="Jennifer", min_length=1, max_length=64)
    tts_voice_other_male: str = Field(default="Aiden", min_length=1, max_length=64)
    tts_voice_player: str = Field(default="Ethan", min_length=1, max_length=64)
    tts_timeout_seconds: float = 30.0

    # Optional proxy for reaching providers outside the local network.
    https_proxy: str | None = Field(default=None, validation_alias=AliasChoices("AI_HTTPS_PROXY"))

    @field_validator("llm_api_key", "dashscope_api_key", mode="before")
    @classmethod
    def _an_empty_key_is_no_key(cls, value: object) -> object:
        # `.env` carries the key as an empty line until there is one.
        if isinstance(value, str) and not value.strip():
            return None
        return value

    @field_validator("tts_provider", mode="before")
    @classmethod
    def _names_from_before_this_version(cls, value: object) -> object:
        # piper is no longer wired in; "openai" meant "a cloud voice", which is DashScope now.
        return (
            {"piper": "none", "openai": "dashscope"}.get(value, value)
            if isinstance(value, str)
            else value
        )

    @model_validator(mode="after")
    def _check_rules(self) -> Settings:
        problems: list[tuple[str, str]] = []

        if self.host not in _LOOPBACK_HOSTS:
            problems.append(
                (
                    f"{ENV_PREFIX}HOST",
                    "本服务持有模型密钥，只允许监听本机（127.0.0.1 或 localhost）",
                )
            )
        if not 1 <= self.port <= 65535:
            problems.append((f"{ENV_PREFIX}PORT", "必须在 1 到 65535 之间"))

        if self.log_level.upper() not in _LOG_LEVELS:
            problems.append((f"{ENV_PREFIX}LOG_LEVEL", "不是合法的日志级别"))

        token = self.internal_token.get_secret_value()
        if not token:
            reason = "没有设置"
        elif is_placeholder_secret(token):
            reason = "是占位值，必须换成真实的密钥"
        elif len(token) < TOKEN_MIN_LEN:
            reason = f"太短，至少需要 {TOKEN_MIN_LEN} 个字符"
        else:
            reason = ""
        if reason:
            problems.append((INTERNAL_TOKEN_VARIABLE, reason))
        elif self.env == "production" and token.startswith("test-only-"):
            problems.append((INTERNAL_TOKEN_VARIABLE, "production 环境不能使用测试密钥"))

        for variable, url in (
            (f"{ENV_PREFIX}LLM_BASE_URL", self.llm_base_url),
            (f"{ENV_PREFIX}DASHSCOPE_BASE_URL", self.dashscope_base_url),
        ):
            if not url.startswith(("http://", "https://")):
                problems.append((variable, "必须以 http:// 或 https:// 开头"))

        for variable, key in (
            (f"{ENV_PREFIX}LLM_API_KEY", self.llm_api_key),
            (f"{ENV_PREFIX}DASHSCOPE_API_KEY", self.dashscope_api_key),
        ):
            value = key.get_secret_value() if key is not None else ""
            if value and is_placeholder_secret(value):
                problems.append((variable, "是占位值：填真实的密钥，或者留空"))

        for variable, seconds in (
            (f"{ENV_PREFIX}LLM_TIMEOUT_SECONDS", self.llm_timeout_seconds),
            (f"{ENV_PREFIX}IMAGE_TIMEOUT_SECONDS", self.image_timeout_seconds),
            (f"{ENV_PREFIX}TTS_TIMEOUT_SECONDS", self.tts_timeout_seconds),
        ):
            if not 0 < seconds <= 600:
                problems.append((variable, "必须在 0 到 600 秒之间"))

        if problems:
            raise SettingsError(problems)
        return self

    @property
    def db_socket(self) -> str | None:
        """Use the project socket for first login to the managed MySQL instance."""
        if (
            self.local_data_dir is None
            or self.db_host not in {"127.0.0.1", "localhost"}
            or self.db_port != self.local_mysql_port
        ):
            return None
        path = self.local_data_dir / "mysql.sock"
        return str(path) if path.is_socket() else None

    @property
    def media_key(self) -> str | None:
        """The key for illustrations and speech. DashScope's own when there is
        one; otherwise the dialogue's, which is the same key while both are on
        Bailian — so one key in `.env` opens all three models."""
        for key in (self.dashscope_api_key, self.llm_api_key):
            if key is not None:
                return key.get_secret_value()
        return None

    def models(self) -> dict[str, str]:
        """What answers each kind of request: for the log at start and for the
        readiness check. Says "demo" or "off" where nothing is configured, and
        never a key."""
        key = self.llm_api_key.get_secret_value() if self.llm_api_key is not None else None
        if self.llm_provider == "scripted" or (self.llm_provider == "openai" and key is None):
            dialogue = "demo"
        else:
            dialogue = self.llm_model
        media = self.media_key is not None
        return {
            "dialogue": dialogue,
            "illustration": self.image_model
            if self.image_provider == "dashscope" and media
            else "off",
            "speech": self.tts_model if self.tts_provider == "dashscope" and media else "off",
        }

    @classmethod
    def load(cls) -> Settings:
        """Read settings from `.env` and the environment, or explain what is wrong."""
        dotenv = _find_dotenv()
        try:
            return cls(_env_file=dotenv if dotenv is not None else None)
        except ValidationError as error:
            # Name the environment variable behind each invalid value.
            problems = [(variable_name(item["loc"]), item["msg"]) for item in error.errors()]
            raise SettingsError(problems) from error


def variable_name(location: tuple[str | int, ...]) -> str:
    """The environment variable an operator would set for a field path."""
    name = str(location[0]) if location else ""
    field = Settings.model_fields.get(name)
    aliases = field.validation_alias if field is not None else None
    if isinstance(aliases, AliasChoices):
        return str(aliases.choices[0])
    return f"{ENV_PREFIX}{name.upper()}"
