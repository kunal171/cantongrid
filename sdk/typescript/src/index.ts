import { contractQueries } from "./contracts.js";
import { deliveryQueries } from "./delivery.js";
import { graphqlQuery } from "./graphql.js";
import { modelQueries } from "./models.js";
import { reconciliationQueries } from "./reconciliation.js";
import { createTransport } from "./transport.js";
import type { CantonGridOptions, RequestOptions } from "./transport.js";

export { CantonGridError } from "./transport.js";
export type {
  CantonGridOptions, ErrorCode, Fetch, PageOptions, RequestOptions, UnavailableCoverage,
} from "./transport.js";
export type {
  Contract, ContractPage, ContractValue, HistoricalProvenance, LifecycleEvent,
  LineageEdge, LineageProvenance, LiveProvenance, Page, TemplateId,
  TransactionProvenance, TransactionRecord,
} from "./contracts.js";
export type {
  AggregateRow, Comparison, JoinedRow, ModelField, ModelFilters, ModelIdentity,
  ModelMetadata, ModelPage, ModelQuery, ModelRow, ProjectedValue, ProjectedValues,
  ProjectionDiagnostic, Relationship, Sort,
} from "./models.js";
export type {
  Bootstrap, DeliveryPage, PollOptions, SnapshotPage, Subscription, SubscriptionStart,
} from "./delivery.js";
export type { ReconciliationPin, ReconciliationReport } from "./reconciliation.js";
export type { GraphqlOptions, GraphqlRequest } from "./graphql.js";

/** Instantiate with the current app caller's bearer or a scoped worker's bearer provider. */
export function createCantonGridClient(options: CantonGridOptions) {
  const request = createTransport(options);
  return {
    contracts: contractQueries(request),
    models: modelQueries(request),
    delivery: deliveryQueries(request),
    reconciliation: reconciliationQueries(request),
    graphql: graphqlQuery(request),
    health(options?: RequestOptions) {
      return request<{ status: "ready"; formatVersion: 1 }>("/v1/health", options);
    },
  };
}

export type CantonGridClient = ReturnType<typeof createCantonGridClient>;
