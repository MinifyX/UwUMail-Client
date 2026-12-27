import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Button, ICONS } from "@uwusuite/design";
import { useId, useRef, useState } from "react";
import { backend, isTauri } from "@/backend/backend";
import { searchServer } from "@/backend/mobile";
import type { ContactMailView, ContactRecord } from "@/backend/types";
import { LoadFailed } from "@/components/ui/LoadFailed";
import { useT } from "@/i18n";
import { keepFocus } from "@/lib/focus";
import { flattenThreads, queryKeys, useThreadActions, useVisibleAccounts } from "@/lib/queries";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { ThreadRow } from "../mail/ThreadRow";

const PAGE = 10;

function openMail(threadId: string) {
  const ui = useUi.getState();
  ui.setSection("mail");
  ui.selectThread(threadId);
}

/** The mail from and to a contact's addresses, newest first; a click opens it in Mail. */
export function ContactMails({ contact }: { contact: ContactRecord }) {
  const { t } = useT();
  const client = useQueryClient();
  const titleId = useId();
  const title = useRef<HTMLHeadingElement>(null);
  const density = useSettings((s) => s.listDensity);
  const actions = useThreadActions();
  const { accounts, accountIds } = useVisibleAccounts();
  const [searching, setSearching] = useState(false);
  const addresses = contact.emails.map((email) => email.address);
  const view: ContactMailView = { kind: "contact", addresses };
  const scope = { view, filter: "all", conversations: false, accountIds: accountIds ?? undefined } as const;
  const { data, isPending, isError, refetch, hasNextPage, fetchNextPage, isFetchingNextPage } = useInfiniteQuery({
    queryKey: [...queryKeys.threads, view, accountIds],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) => backend().listThreads({ ...scope, cursor: pageParam, limit: PAGE }),
    getNextPageParam: (page) => page.nextCursor,
    enabled: accountIds !== null,
  });
  const threads = flattenThreads(data?.pages);

  const loadMore = async () => {
    const giveBack = keepFocus(() => title.current);
    await fetchNextPage();
    giveBack();
  };

  // Only the newest mail of a folder is on the device; what the server finds joins it and shows in the list.
  const askServer = async () => {
    const giveBack = keepFocus(() => title.current);
    setSearching(true);
    try {
      for (const address of addresses) {
        for (const field of ["from", "to"]) {
          await searchServer({ ...scope, search: `${field}:${address}`, limit: 200 });
        }
      }
      await client.invalidateQueries({ queryKey: queryKeys.threads });
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      toast(t("mobile.serverSearch.failed", { reason }), "error");
    } finally {
      setSearching(false);
      giveBack();
    }
  };

  return (
    <section aria-labelledby={titleId} className="mx-auto mt-6 flex max-w-[560px] flex-col gap-2">
      <h2 ref={title} id={titleId} className="px-3 text-[14px] font-bold">
        {t("contacts.mails.title")}
      </h2>
      {isPending ? (
        <p role="status" className="px-3 text-meta text-muted">
          {t("list.loading")}
        </p>
      ) : isError && !data ? (
        <LoadFailed message={t("contacts.mails.failed")} onRetry={() => void refetch()} />
      ) : threads.length === 0 ? (
        <p className="px-3 text-meta text-muted">{t("contacts.mails.empty")}</p>
      ) : (
        <ul aria-labelledby={titleId} className="flex flex-col gap-0.5">
          {threads.map((thread) => (
            <li key={thread.id}>
              <ThreadRow
                thread={thread}
                variant="pro"
                density={density}
                selected={false}
                accounts={accounts}
                showAccount={accounts.length > 1}
                actions={actions}
                onSelect={() => openMail(thread.id)}
              />
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap gap-2 px-3">
        {hasNextPage && (
          <Button size="sm" busy={isFetchingNextPage} onClick={() => void loadMore()}>
            {t("list.loadMore")}
          </Button>
        )}
        {isTauri() && data && (
          <Button size="sm" icon={ICONS.server} busy={searching} onClick={() => void askServer()}>
            {searching ? t("mobile.serverSearch.searching") : t("mobile.serverSearch.button")}
          </Button>
        )}
      </div>
    </section>
  );
}
