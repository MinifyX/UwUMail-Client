import type { AssistLabel } from "@/backend/types";

/** What a label has unless it says otherwise, as the server makes one. */
export const LABEL_DEFAULTS = {
  base: null,
  auto: true,
  rules: null,
  detector: null,
  learnSenders: true,
  classifier: true,
  totalEmails: null,
  unreadEmails: null,
  examples: 0,
  previousDescription: null,
} as const satisfies Omit<AssistLabel, "id" | "name" | "description" | "keyword" | "color">;
