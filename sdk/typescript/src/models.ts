import type { Page } from "./contracts.js";
import { CantonGridError, segment } from "./transport.js";
import type { PageOptions, RequestOptions, Transport } from "./transport.js";

/** Int64 and Numeric values on the wire are strings, including values within Number's safe range. */
export type ProjectedValue = string | boolean | null;
export type ProjectedValues = Record<string, ProjectedValue>;
export type Comparison = "eq" | "ne" | "gt" | "gte" | "lt" | "lte" | "isNull";
type Equality<T> = { eq?: T; ne?: T };
type Range = Partial<Record<"gt" | "gte" | "lt" | "lte", string>>;

/** The model schema determines whether a string field supports ranges. */
export type ModelFilters<T extends object> = {
  [K in Extract<keyof T, string>]?:
    Equality<Extract<T[K], string | boolean>> &
    (string extends T[K] ? Range : object) &
    (null extends T[K] ? { isNull?: boolean } : object);
};

export interface Sort<K extends string = string> {
  field: K;
  direction?: "asc" | "desc";
}

export interface ModelQuery<T extends object = ProjectedValues> extends PageOptions {
  /** Use the generated model constant to reject a page from a different revision. */
  expectedFingerprint?: string;
  filters?: ModelFilters<T>;
  sort?: Sort<Extract<keyof T, string>> | readonly Sort<Extract<keyof T, string>>[];
}

export interface ModelField {
  name: string;
  kind: string;
  nullable: boolean;
  scale: number | null;
  operators: Comparison[];
}

export interface ModelIdentity {
  namespace: string;
  name: string;
  revision: string;
  fingerprint: string;
}

export interface ModelMetadata extends ModelIdentity {
  queryField: string;
  diagnosticQueryField: string;
  fields: ModelField[];
  relationshipQueryFields?: string[];
  joinQueryFields?: string[];
  aggregateQueryField?: string;
  aggregateFields?: ModelField[];
}

export type ModelPage<T> = Page<T> & { fingerprint: string };
export type ModelRow<T> = { contractId: string; values: T };
export type AggregateRow<T> = { groupKey: string; values: T };

export interface Relationship {
  sourceContractId: string;
  targetContractId: string;
  relationship: "declared";
  declaration: string;
  declarationRevision: string;
  sourceModelRevision: string;
  targetModelRevision: string;
  sourceFingerprint: string;
  targetFingerprint: string;
  coverage: "current_active_projection";
  depth: 1;
}

export type JoinedRow<S, T> = Relationship & { joinKind: "inner"; sourceValues: S; targetValues: T };

export interface ProjectionDiagnostic {
  contractId: string;
  namespace: string;
  model: string;
  revision: string;
  fingerprint: string;
  status: "matched" | "filtered" | "invalid";
  errorCode: string | null;
  active: boolean;
  projection: "consistent" | "missing" | "different" | "unexpected" | "evaluation_failed";
  coverage: "current_projection_diagnostic";
}

function modelPath(namespace: string, name: string) {
  return `/v1/models/${segment(namespace)}/${segment(name)}`;
}

export function modelQueries(request: Transport) {
  return {
    list(options?: RequestOptions) {
      return request<{ models: ModelMetadata[] }>("/v1/models", options);
    },
    describe(namespace: string, name: string, options?: RequestOptions) {
      return request<ModelMetadata>(modelPath(namespace, name), options);
    },
    /** Pass the generated values interface for field-specific filters, sorts and results. */
    async query<T extends object = ProjectedValues>(
      namespace: string, name: string,
      { signal, cursor, limit, filters, sort, expectedFingerprint }: ModelQuery<T> = {},
    ) {
      const page = await request<ModelPage<ModelRow<T>>>(`${modelPath(namespace, name)}/query`,
        { signal, body: { cursor, limit, filters, sort } });
      if (expectedFingerprint !== undefined && page.fingerprint !== expectedFingerprint) {
        throw new CantonGridError("schema_mismatch");
      }
      return page;
    },
    aggregate<T extends object = ProjectedValues>(
      namespace: string, name: string, { signal, limit, cursor }: PageOptions = {},
    ) {
      return request<ModelPage<AggregateRow<T>>>(`${modelPath(namespace, name)}/aggregate`,
        { signal, body: { limit, cursor } });
    },
    relationships(
      namespace: string, name: string, relationship: string, contractId: string,
      { signal, limit, cursor }: PageOptions = {},
    ) {
      return request<ModelPage<Relationship>>(
        `${modelPath(namespace, name)}/relationships/${segment(relationship)}/query`,
        { signal, body: { contract_id: contractId, limit, cursor } });
    },
    join<S extends object = ProjectedValues, T extends object = ProjectedValues>(
      namespace: string, name: string, relationship: string, contractId: string,
      { signal, limit, cursor }: PageOptions = {},
    ) {
      return request<ModelPage<JoinedRow<S, T>>>(
        `${modelPath(namespace, name)}/joins/${segment(relationship)}/query`,
        { signal, body: { contract_id: contractId, limit, cursor } });
    },
    inspect(namespace: string, name: string, contractId: string, { signal }: RequestOptions = {}) {
      return request<ModelPage<ProjectionDiagnostic>>(`${modelPath(namespace, name)}/inspect`,
        { signal, body: { contract_id: contractId } });
    },
  };
}
