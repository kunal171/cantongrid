import { createCantonGridClient } from "@cantongrid/sdk";
import type { AggregateRow, ContractPage, JoinedRow, LifecycleEvent, ModelPage, ModelRow } from "@cantongrid/sdk";

interface MarketValues {
  readonly amount: string;
  readonly open: boolean;
  readonly note: string | null;
}

async function checkTypes() {
  const client = createCantonGridClient({ baseUrl: "https://index.example", token: async () => "a.b.c" });
  const page: ModelPage<ModelRow<MarketValues>> = await client.models.query<MarketValues>("demo", "markets", {
    filters: { amount: { gte: "9007199254740993.10" }, open: { eq: true }, note: { isNull: true } },
    sort: [{ field: "amount", direction: "desc" }],
  });
  const history: ContractPage<LifecycleEvent> = await client.contracts.history({ cursor: page.nextCursor });
  const groups: ModelPage<AggregateRow<{ total: string }>> =
    await client.models.aggregate<{ total: string }>("demo", "markets");
  const join: ModelPage<JoinedRow<MarketValues, { supply: string }>> =
    await client.models.join<MarketValues, { supply: string }>("demo", "markets", "supply", "contract");
  const gql = await client.graphql<{ activeContracts: { visibleTotal: string } }, { limit: number }>({
    query: "query Read($limit: Int) { activeContracts(limit: $limit) { visibleTotal } }",
    variables: { limit: 10 },
  });
  // @ts-expect-error Financial filters require exact strings.
  await client.models.query<MarketValues>("demo", "markets", { filters: { amount: { gte: 1.2 } } });
  // @ts-expect-error Booleans support equality, not a numeric range.
  await client.models.query<MarketValues>("demo", "markets", { filters: { open: { gt: "100" } } });
  // @ts-expect-error An ad hoc field isn't in the generated model.
  await client.models.query<MarketValues>("demo", "markets", { sort: { field: "unknown" } });
  // @ts-expect-error Historical offsets use the exact string encoding.
  await client.contracts.asOf(9007199254740993);
  // @ts-expect-error Aggregates have no per-contributor filter.
  await client.models.aggregate("demo", "markets", { filters: { open: { eq: true } } });
  return { page, history, groups, join, gql };
}

void checkTypes;
