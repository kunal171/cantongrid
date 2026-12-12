import { CantonGridError, isObject } from "./transport.js";
import type { RequestOptions, Transport } from "./transport.js";

const endpoints = {
  contracts: "/graphql",
  models: "/models/graphql",
  reconciliation: "/reconciliation/graphql",
} as const;

export interface GraphqlRequest<V extends object = Record<string, unknown>> {
  query: string;
  variables?: V;
  operationName?: string;
}

export interface GraphqlOptions extends RequestOptions {
  schema?: keyof typeof endpoints;
}

export function graphqlQuery(request: Transport) {
  /** Type parameters describe a generated operation result and its variables. */
  return async function graphql<T extends object, V extends object = Record<string, unknown>>(
    operation: GraphqlRequest<V>, { schema = "contracts", signal }: GraphqlOptions = {},
  ): Promise<T> {
    // A JavaScript caller can pass arbitrary input even when the TypeScript union is narrow.
    if (!Object.hasOwn(endpoints, schema)) throw new TypeError("Invalid CantonGrid GraphQL schema");
    const { query, variables, operationName } = operation;
    const result = await request<{ data?: unknown; errors?: unknown }>(endpoints[schema],
      { signal, body: { query, variables, operationName } });
    if (Array.isArray(result.errors) && result.errors.length > 0) {
      // Never return successful sibling results from a failed operation.
      throw new CantonGridError("graphql");
    }
    if (!isObject(result.data) || (result.errors !== undefined && !Array.isArray(result.errors))) {
      throw new CantonGridError("invalid_response");
    }
    return result.data as T;
  };
}
