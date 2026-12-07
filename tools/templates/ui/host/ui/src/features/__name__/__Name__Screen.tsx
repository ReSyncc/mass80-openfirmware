import { useCallback, useEffect, useState } from "react";
import { DeviceGate } from "../../components/DeviceGate";
import { PageHeader } from "../../components/PageHeader";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import type { @Name@State } from "./types";

function @Name@Body() {
  const { client } = useService();
  const [state, setState] = useState<@Name@State | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setState(await client.@name@Get());
      setError(null);
    } catch (e) {
      setError(describeError(e));
    }
  }, [client]);

  useEffect(() => {
    void load();
  }, [load]);

  if (error) {
    return (
      <div className="card" role="alert">
        <p className="error-text">Could not load: {error}</p>
        <button type="button" className="btn" onClick={() => void load()}>
          Retry
        </button>
      </div>
    );
  }
  if (!state) return <p className="muted" role="status">Loading…</p>;
  return (
    <section className="card" aria-labelledby="@name@-state">
      <h2 id="@name@-state">State</h2>
      <pre className="mono">{JSON.stringify(state, null, 2)}</pre>
    </section>
  );
}

export function @Name@Screen() {
  return (
    <>
      <PageHeader title="@Name@" />
      <DeviceGate>
        <@Name@Body />
      </DeviceGate>
    </>
  );
}
