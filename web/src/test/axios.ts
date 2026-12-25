import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from 'axios';

import { AxiosError } from 'axios';

/** Builds the answer to one request. */
export type Answer = (config: InternalAxiosRequestConfig) => AxiosResponse;

/**
 * The answer as the built-in adapters hand it over: kept when it is a success,
 * thrown as an `AxiosError` that carries it when it is not.
 *
 * This is what makes a failure a failure for the client. An answer handed
 * back as it is is taken for a good one whatever its status — the adapters
 * are where the status is looked at — and then nothing reacts to it: a 401
 * would not be renewed, and the session would never end.
 */
function settled(config: InternalAxiosRequestConfig, response: AxiosResponse): AxiosResponse {
  if (config.validateStatus?.(response.status)) return response;
  const message = `Request failed with status code ${response.status}`;
  const code = response.status >= 500 ? AxiosError.ERR_BAD_RESPONSE : AxiosError.ERR_BAD_REQUEST;
  throw new AxiosError(message, code, config, {}, response);
}

/** An axios adapter that replays scripted answers, rejecting what is not a success. */
export function adapterPlaying(answers: Answer[]): AxiosAdapter {
  const queue = [...answers];
  return async (config) => {
    const answer = queue.shift();
    if (!answer) throw new Error('the test scripted fewer answers than the code made requests');
    return settled(config, answer(config));
  };
}

/**
 * An axios adapter that answers every request from one function, rejecting
 * what is not a success — for a wire whose answers depend on what was asked,
 * or on what happened before.
 */
export function adapterAnswering(answer: Answer): AxiosAdapter {
  return async (config) => settled(config, answer(config));
}

/** An axios adapter that fails every request before there is a response. */
export function adapterFailingWith(
  makeError: (config: InternalAxiosRequestConfig) => Error,
): AxiosAdapter {
  return async (config) => {
    throw makeError(config);
  };
}

/** A successful envelope. */
export function envelopeOf(
  code: string,
  message: string,
  data: unknown,
  requestId: string,
): Answer {
  return (config) => ({
    config,
    status: 200,
    statusText: 'OK',
    headers: {},
    data: { code, message, data, request_id: requestId },
  });
}

/** A failed answer in the backend's envelope shape. */
export function envelopeError(
  status: number,
  code: string,
  message: string,
  requestId: string,
  data: unknown = null,
): Answer {
  return (config) => ({
    config,
    status,
    statusText: '',
    headers: { 'x-request-id': requestId },
    data: { code, message, data, request_id: requestId },
  });
}
