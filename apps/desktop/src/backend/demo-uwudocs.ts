// The demo's link with a document archive (UwUDocs, Paperless-ngx or Papra); it starts over with every reload.

import { BackendError } from "./backend";
import type { UwuDocsFiled, UwuDocsPatch, UwuDocsStatus } from "./types";

/** The link after a change, checked like the server does (without asking the service). */
export function nextFiling(now: UwuDocsStatus, patch: UwuDocsPatch): UwuDocsStatus {
  const none = { connected: false, kind: null, url: null, organizationId: null, lastError: null, lastSentAt: null };
  if (patch.disconnect) return none;
  const url = patch.url?.trim() || null;
  if (patch.code !== undefined) {
    if (!patch.code.trim().startsWith("uwudocs1:"))
      throw new BackendError("invalid_input", "Das ist kein Verbindungscode von UwUDocs.");
    return { ...none, connected: true, kind: "uwudocs", url: url ?? "https://docs.example.com" };
  }
  if (patch.kind) {
    const organizationId = patch.kind === "papra" ? patch.organizationId?.trim() || null : null;
    if (!url || !patch.token?.trim() || (patch.kind === "papra" && !organizationId))
      throw new BackendError("invalid_input", "Es fehlen Angaben für die Verbindung.");
    return { ...none, connected: true, kind: patch.kind, url, organizationId };
  }
  if (!url || now.kind !== "uwudocs")
    throw new BackendError("invalid_input", "Nur bei UwUDocs lässt sich die Adresse allein ändern.");
  return { ...now, url };
}

export class DemoFiled {
  private filed = new Map<string, Set<string | null>>();

  /** Like the server: refuses a second time unless `again`. */
  send(messageId: string, attachmentId: string | null, again: boolean) {
    const parts = this.filed.get(messageId) ?? new Set();
    if (!again && parts.has(attachmentId)) throw new BackendError("already_filed", "Das ist schon abgelegt.");
    this.filed.set(messageId, parts.add(attachmentId));
  }

  of(messageId: string): UwuDocsFiled {
    const parts = [...(this.filed.get(messageId) ?? [])];
    return { mail: parts.includes(null), attachments: parts.filter((part) => part !== null) };
  }
}
