export type ServiceErrorKind = "service_down" | "rpc" | "internal";

/** Error thrown by every ServiceClient method. */
export class ServiceError extends Error {
  readonly kind: ServiceErrorKind;
  readonly code?: number;
  readonly data?: unknown;

  constructor(kind: ServiceErrorKind, message: string, code?: number, data?: unknown) {
    super(message);
    this.name = "ServiceError";
    this.kind = kind;
    this.code = code;
    this.data = data;
  }

  static rpc(code: number, message: string, data?: unknown): ServiceError {
    return new ServiceError("rpc", message, code, data);
  }

  static serviceDown(message = "The m80d service is not running."): ServiceError {
    return new ServiceError("service_down", message);
  }
}

/** Converts whatever `invoke` rejected with (the Rust `UiError`) into a ServiceError. */
export function toServiceError(e: unknown): ServiceError {
  if (e instanceof ServiceError) return e;
  if (e && typeof e === "object" && "kind" in e) {
    const o = e as { kind: string; message?: string; code?: number; data?: unknown };
    if (o.kind === "service_down") return ServiceError.serviceDown(o.message);
    if (o.kind === "rpc" && typeof o.code === "number") {
      return ServiceError.rpc(o.code, o.message ?? "Request failed", o.data);
    }
    return new ServiceError("internal", o.message ?? "Unexpected error");
  }
  return new ServiceError("internal", e instanceof Error ? e.message : String(e));
}

function deviceMsg(data: unknown): string | undefined {
  if (data && typeof data === "object") {
    const d = data as { device_msg?: unknown; device_error?: unknown };
    if (typeof d.device_msg === "string" && d.device_msg) return d.device_msg;
    if (typeof d.device_error === "string" && d.device_error) return d.device_error;
  }
  return undefined;
}

/** A human-readable one-liner for an error from the service. */
export function describeError(e: unknown): string {
  const err = toServiceError(e);
  if (err.kind === "service_down") return "The m80d service is not running.";
  if (err.kind === "internal") return err.message;
  switch (err.code) {
    case -32000:
      return "The keyboard is not connected.";
    case -32001: {
      const m = deviceMsg(err.data);
      return m ? `The keyboard refused the request: ${m}.` : "The keyboard refused the request.";
    }
    case -32002:
      return "The keyboard did not answer in time.";
    case -32003:
      return "This keyboard firmware does not support that.";
    case -32004:
      return `Local file problem: ${err.message}`;
    case -32005:
      return `Invalid plugin package: ${err.message}`;
    case -32006:
      return "The connection to the keyboard was lost during the operation.";
    case -32602:
      return `Invalid input: ${err.message}`;
    default:
      return err.message;
  }
}
