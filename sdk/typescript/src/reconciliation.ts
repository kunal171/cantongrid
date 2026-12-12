import type { ModelIdentity } from "./models.js";
import { segment } from "./transport.js";
import type { RequestOptions, Transport } from "./transport.js";

export interface ReconciliationPin {
  name: string;
  namespace: string;
  model: string;
  modelRevision: string;
  modelFingerprint: string;
  policyName: string;
  policyRevision: string;
  policyFingerprint: string;
}

export interface ReconciliationReport {
  formatVersion: 2;
  policy: { name: string; revision: string; fingerprint: string };
  model: ModelIdentity;
  definitionFingerprint: string;
  scopeFingerprint: string;
  inputFingerprint: string;
  status: "evaluated";
  comparison: "satisfied" | "violated" | "unavailable";
  coverage: "retained_indexed_prefix";
  completeWithinConfiguredScope: true;
  contracts: string;
  checks: { name: string; satisfied: string; violated: string; unavailable: string }[];
}

export function reconciliationQueries(request: Transport) {
  return {
    list(options?: RequestOptions) {
      return request<{ policies: ReconciliationPin[] }>("/v1/reconciliation", options);
    },
    /** Evaluate an operator-configured policy on a server with reconciliation enabled. */
    query(name: string, { signal }: RequestOptions = {}) {
      return request<ReconciliationReport>(`/v1/reconciliation/${segment(name)}/query`,
        { signal, body: {} });
    },
  };
}
