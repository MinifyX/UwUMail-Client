import { Button, Icon, ICONS } from "@uwusuite/design";
import { useState } from "react";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { toast } from "@/state/toasts";
import { reviewOf } from "./space";
import { useDoneTasks, useSpaceActions, useSpaceTasks, useSpaceUi } from "./useSpace";

/**
 * "Was hast du heute geschafft?": the tasks done today and the ones still open in today, which
 * move to tomorrow with one press. Opened by the evening review's push or by hand; the lists come
 * from the server, the push only says when.
 */
export function ReviewDialog({ accountId }: { accountId: string | null }) {
  const { t } = useT();
  const review = useSpaceUi((s) => s.review);
  const open = review !== null && !!accountId;
  const today = todayKey();
  const date = review?.pushed?.date ?? today;
  // A review opened after midnight looks back only: today's open tasks are not that day's.
  const past = date !== today;
  const { data: done = [], isSuccess } = useDoneTasks(accountId, open);
  const { data: tasks = [] } = useSpaceTasks(accountId);
  const actions = useSpaceActions(accountId);
  const [moving, setMoving] = useState(false);
  const lists = reviewOf(done, tasks, date);
  // The push's titles until the server's list is there.
  const doneTitles = isSuccess ? lists.done.map((task) => task.title) : (review?.pushed?.done ?? []);
  const close = () => useSpaceUi.getState().setReview(null);
  const move = async () => {
    setMoving(true);
    const result = await actions.moveToTomorrow(lists.left.map((task) => task.id));
    setMoving(false);
    if (result === null) return;
    if (result.moved > 0) toast(t("space.review.moved", { count: result.moved }), "success");
    if (result.notMoved > 0) toast(t("space.review.notMoved", { count: result.notMoved }), "info");
    close();
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("space.review.title")}
      width="md"
      footer={
        <>
          <Button variant="ghost" onClick={close}>
            {t("space.review.close")}
          </Button>
          {!past && lists.left.length > 0 && (
            <Button variant="primary" busy={moving} onClick={() => void move()}>
              <Icon icon={ICONS.next} size="sm" />
              {t("space.review.move", { count: lists.left.length })}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-4 px-6 pb-5">
        <section aria-labelledby="uwu-review-done">
          <h3 id="uwu-review-done" className="pb-1 text-meta font-bold tracking-wide text-muted uppercase">
            {t("space.review.done", { count: doneTitles.length })}
          </h3>
          {doneTitles.length > 0 ? (
            <ul className="flex flex-col gap-1">
              {doneTitles.map((title, index) => (
                <li key={index} className="flex items-center gap-2 text-[14px]">
                  <Icon icon={ICONS.success} size="sm" className="shrink-0 text-accent-ink" />
                  <span className="min-w-0 truncate">{title || t("space.task.untitled")}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-[13px] text-muted">{t("space.review.noneDone")}</p>
          )}
        </section>
        {!past && (
          <section aria-labelledby="uwu-review-left">
            <h3 id="uwu-review-left" className="pb-1 text-meta font-bold tracking-wide text-muted uppercase">
              {t("space.review.left", { count: lists.left.length })}
            </h3>
            {lists.left.length > 0 ? (
              <ul className="flex flex-col gap-1">
                {lists.left.map((task) => (
                  <li key={task.id} className="flex items-center gap-2 text-[14px]">
                    <Icon icon={ICONS.pending} size="sm" className="shrink-0 text-muted" />
                    <span className="min-w-0 truncate">{task.title || t("space.task.untitled")}</span>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-[13px] text-muted">{t("space.review.noneLeft")}</p>
            )}
          </section>
        )}
      </div>
    </Dialog>
  );
}
