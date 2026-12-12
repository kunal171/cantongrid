import { pageQuery, segment } from "./transport.js";
import type { PageOptions, Transport } from "./transport.js";

export interface Page<T> {
  items: T[];
  visibleTotal: string;
  nextCursor: string | null;
}

export interface TemplateId {
  package_id: string;
  module: string;
  entity: string;
}

/** Canonical payloads keep the source encoding, including untouched raw JSON text. */
export type ContractValue =
  | { type: "raw_json" | "text" | "party" | "int64"; value: string }
  | { type: "bool"; value: boolean }
  | { type: "numeric"; value: { decimal: string; scale: number } }
  | { type: "enum"; value: { type_id: string; constructor: string } }
  | { type: "optional"; value: ContractValue | null }
  | { type: "list"; value: ContractValue[] }
  | { type: "record"; value: Record<string, ContractValue> };

export interface Contract<T = ContractValue> {
  contractId: string;
  template: TemplateId;
  payload: T;
  createEventId: string;
}

export interface LifecycleEvent {
  eventId: string;
  contractId: string;
  kind: "create" | "archive";
  template: TemplateId;
  payload: ContractValue | null;
  observedAtMicros: string | null;
  ledgerAtMicros: string | null;
  sourceOffset: string | null;
  snapshotObservation: boolean | null;
  visibilityEvidence: "source_witness_policy" | "prior_create_policy";
}

interface SourceIdentity {
  source: string;
  network: string;
  generation: number;
}

export interface LiveProvenance extends SourceIdentity {
  coverage: "bootstrapping" | "partial_history" | "unknown";
  sourceLocalWatermark: string | null;
  historyFromOffset: string | null;
  observedAgeSeconds: number | null;
  freshness: "recently_observed" | "stale_or_unknown";
  payloadEncoding: "raw_json";
  archiveEvidence: "prior_create_dependency";
}

export interface HistoricalProvenance extends SourceIdentity {
  coverage: "observed_retained";
  completeWithinConfiguredScope: true;
  asOfOffset: string;
  historyFromOffset: string | null;
  timeDomain: "source_local_offset";
  projection: "canonical_immutable_contracts";
  modelRevision: null;
  applicationEffectiveTime: "not_inferred";
}

export interface LineageEdge {
  parentContractId: string;
  childContractId: string;
  parentTemplate: TemplateId;
  childTemplate: TemplateId;
  relationship: "observed_direct";
  proof: "complete_source_subtree";
  sourceOffset: string;
  exerciseNodeId: string;
  creationNodeId: string;
  choice: string;
}

export type LineageProvenance = Omit<LiveProvenance, "coverage"> & {
  coverage: "partial_recorded_evidence";
  complete: false;
  depth: 1;
};

export type TransactionRecord =
  { ordinal: string; contractId: string; template: TemplateId } &
  ({ kind: "create" | "archive" } | { kind: "exercise"; choice: string; consuming: boolean });

export interface TransactionProvenance {
  coverage: "partial_recorded_evidence";
  complete: false;
  view: "flat_authorized_records";
  order: "visible_record_ordinal";
  payloadsIncluded: false;
}

export type ContractPage<T, P = LiveProvenance> = Page<T> & { provenance: P };

export function contractQueries(request: Transport) {
  return {
    /** Active contracts visible to the caller at the current indexed boundary. */
    list({ signal, ...page }: PageOptions = {}) {
      return request<ContractPage<Contract>>("/v1/contracts", { signal, query: pageQuery(page) });
    },
    /** Retained create/archive history. Every page is independently authorized. */
    history({ signal, ...page }: PageOptions = {}) {
      return request<ContractPage<LifecycleEvent>>("/v1/events", { signal, query: pageQuery(page) });
    },
    /** Experimental canonical history uses an exact source-local offset string. */
    asOf(asOfOffset: string, { signal, ...page }: PageOptions = {}) {
      const query = pageQuery(page);
      query.set("asOfOffset", asOfOffset);
      return request<ContractPage<Contract, HistoricalProvenance>>("/v1/contracts/as-of", { signal, query });
    },
    lineage(contractId: string, direction: "parents" | "children", { signal, ...page }: PageOptions = {}) {
      const query = pageQuery(page);
      query.set("direction", direction);
      return request<ContractPage<LineageEdge, LineageProvenance>>(
        `/v1/contracts/${segment(contractId)}/lineage`, { signal, query });
    },
    inspectTransaction(transactionId: string, { signal, ...page }: PageOptions = {}) {
      return request<ContractPage<TransactionRecord, TransactionProvenance>>(
        `/v1/inspect/transactions/${segment(transactionId)}`, { signal, query: pageQuery(page) });
    },
  };
}
