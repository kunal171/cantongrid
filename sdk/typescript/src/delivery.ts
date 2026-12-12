import type { Contract, LifecycleEvent, Page } from "./contracts.js";
import { pageQuery, segment } from "./transport.js";
import type { PageOptions, RequestOptions, Transport } from "./transport.js";

export type SubscriptionStart = "retained" | "now";

interface Registration {
  id: string;
  cursor: string;
  expiresAtSeconds: string;
  formatVersion: 1;
  delivery: "at_least_once";
}

export interface Subscription extends Registration {
  start: SubscriptionStart;
  coverage: "retained_outbox_only";
}

export interface Bootstrap extends Registration {
  snapshotUrl: string;
  atomicHandoff: true;
  coverage: "observed_retained";
}

export interface SnapshotPage extends Page<Contract> {
  formatVersion: 1;
  provenance: {
    coverage: "observed_retained";
    snapshot: "pinned_subscription_baseline";
    currentGrantsRequired: true;
  };
}

export interface DeliveryPage {
  events: LifecycleEvent[];
  nextCursor: string | null;
  more: boolean;
  formatVersion: 1;
  delivery: "at_least_once";
  coverage: "retained_authorized_outbox";
}

export interface PollOptions extends PageOptions {
  waitSeconds?: number;
}

const subscriptionPath = (id: string) => `/v1/subscriptions/${segment(id)}`;

export function deliveryQueries(request: Transport) {
  return {
    subscribe(name: string, start: SubscriptionStart, { signal }: RequestOptions = {}) {
      return request<Subscription>("/v1/subscriptions", { signal, body: { name, start } });
    },
    /** Atomically pair the pinned canonical baseline with the durable feed. */
    bootstrap(name: string, { signal }: RequestOptions = {}) {
      return request<Bootstrap>("/v1/subscriptions/bootstrap", { signal, body: { name } });
    },
    snapshot(id: string, { signal, ...page }: PageOptions = {}) {
      // Build the route from the ID, even if the response included a snapshot URL.
      return request<SnapshotPage>(`${subscriptionPath(id)}/snapshot`,
        { signal, query: pageQuery(page) });
    },
    /** Omit the cursor to resume from the last durable acknowledgement. */
    events(id: string, { signal, waitSeconds, ...page }: PollOptions = {}) {
      const query = pageQuery(page);
      if (waitSeconds !== undefined) query.set("waitSeconds", String(waitSeconds));
      return request<DeliveryPage>(`${subscriptionPath(id)}/events`, { signal, query });
    },
    /** Acknowledge only after committing application effects for the page. */
    acknowledge(id: string, cursor: string, { signal }: RequestOptions = {}) {
      return request<{ ok: true }>(`${subscriptionPath(id)}/acknowledge`, { signal, body: { cursor } });
    },
    cancel(id: string, { signal }: RequestOptions = {}) {
      return request<{ ok: true }>(`${subscriptionPath(id)}/cancel`, { signal, body: {} });
    },
  };
}
