import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { isActive } from "../features/files/logic";
import { toastReason } from "../lifecycle/ProblemBanners";
import { useService } from "../state/ServiceProvider";
import { useToast } from "../state/Toasts";
import { Ctx, type FlowView, type FwState } from "./context";
import { chooseFirmwareFile } from "./file";
import { isSilent } from "./model";
import { T } from "./strings";
import type { FwClient, FwSource, FwStatus } from "./types";
import { UpdateFlow } from "./UpdateFlow";

const isMethodNotFound = (e: unknown) => !!e && typeof e === "object" && (e as { code?: unknown }).code === -32601;

/** The app's fw client and the status the screens show (inside the service providers; main.tsx, test/render.tsx). */
export function FwProvider({ client, children }: { client: FwClient; children: ReactNode }) {
  const toast = useToast();
  const { client: service, connection } = useService();
  const [status, setStatus] = useState<FwStatus | null>(null);
  const [available, setAvailable] = useState<boolean | null>(null);
  const [flow, setFlowState] = useState<FlowView | null>(null);
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  const first = useRef(true);
  const foundAtStart = useRef<number | null>(null);
  const shown = useRef(new Set<number>());
  const dismissing = useRef(new Set<number>());
  const alive = useRef(true);
  const flowRef = useRef<FlowView | null>(null);
  flowRef.current = flow;

  const setFlow = useCallback((f: FlowView | null) => {
    flowRef.current = f;
    setFlowState(f);
  }, []);

  const take = useCallback((s: FwStatus) => {
    if (!alive.current) return;
    if (first.current) {
      first.current = false;
      if (s.job?.result) foundAtStart.current = s.job.job_id;
    }
    setAvailable(true);
    setStatus(s);
  }, []);

  useEffect(() => {
    alive.current = true;
    const off = client.subscribe(take);
    return () => {
      alive.current = false;
      off();
    };
  }, [client, take]);

  // The status at start, and again whenever the service comes back.
  useEffect(() => {
    if (connection !== "up") return;
    let cancelled = false;
    client.status().then(
      (s) => !cancelled && take(s),
      (e) => {
        if (!cancelled && isMethodNotFound(e)) setAvailable(false);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [client, connection, take]);

  // The service stops: the dialog closes, as every dialog does (states.md).
  useEffect(() => {
    if (connection === "down") setFlow(null);
  }, [connection, setFlow]);

  // Jobs the app showed in its flow: remember them, so a result that arrives after the flow was closed is dismissed
  // silently (`updated`, `rehearsed`, `cancelled`), and only those (FU-DC1, FU-DC7).
  useEffect(() => {
    if (flow?.kind === "job" && status?.job && (flow.jobId === null || flow.jobId === status.job.job_id)) shown.current.add(status.job.job_id);
  }, [flow, status]);
  useEffect(() => {
    const job = status?.job;
    if (!job?.result || !isSilent(job) || dismissing.current.has(job.job_id)) return;
    const inFlow = flow?.kind === "job" && (flow.jobId === null || flow.jobId === job.job_id);
    if (inFlow) return; // the flow's own button (Done) or its cancelled handling dismisses it
    if (!shown.current.has(job.job_id) && foundAtStart.current !== job.job_id) return;
    dismissing.current.add(job.job_id);
    client.dismiss(job.job_id).then(take, () => {});
  }, [status, flow, client, take]);

  const closeFlow = useCallback(() => setFlow(null), [setFlow]);

  const openReview = useCallback(
    async (source: FwSource) => {
      const key = source.kind;
      if (busy.has(key)) return;
      setBusy((b) => new Set(b).add(key));
      try {
        const check = await client.check(source);
        let transfers = false;
        try {
          transfers = (await service.filesTransfers()).transfers.some(isActive);
        } catch {
          // no transfer list: no note
        }
        if (alive.current) setFlow({ kind: "review", check, transfers });
      } catch (e) {
        toast.error(T.couldNotCheck(toastReason(e)));
      } finally {
        setBusy((b) => {
          const n = new Set(b);
          n.delete(key);
          return n;
        });
      }
    },
    [client, service, busy, toast, setFlow],
  );

  const chooseFile = useCallback(async () => {
    const path = await chooseFirmwareFile();
    if (path) await openReview({ kind: "file", path });
  }, [openReview]);

  const showJob = useCallback(() => setFlow({ kind: "job", jobId: null }), [setFlow]);

  // The browser demo (`?fwopen=bundled|recovery|previous|job`): opens the flow as the address says.
  useEffect(() => {
    const ask = (client as { demoOpen?: string }).demoOpen;
    if (!ask || status === null) return;
    (client as { demoOpen?: string }).demoOpen = undefined;
    if (ask === "job") showJob();
    else if (ask === "file") void openReview({ kind: "file", path: "/Users/me/m80/firmware/build-hw/m80fw.bin" });
    else void openReview({ kind: ask as "bundled" | "recovery" | "previous" });
  }, [client, status, showJob, openReview]);

  const value = useMemo<FwState>(
    () => ({ client, status, available, flow, setFlow, busy, openReview, chooseFile, showJob, closeFlow, adopt: take }),
    [client, status, available, flow, setFlow, busy, openReview, chooseFile, showJob, closeFlow, take],
  );
  return (
    <Ctx.Provider value={value}>
      {children}
      <UpdateFlow />
    </Ctx.Provider>
  );
}

export { useFw, useFwOptional, useEffectiveSafeMode } from "./context";
export type { FlowView, FwState } from "./context";
