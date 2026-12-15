import { Nyu, type NyuPose } from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, type CSSProperties } from "react";
import { finishNyu, type Cameo, type CameoName } from "./cameo";
import "./cameos.css";

// Loaded lazily by <NyuStage/> the first time Nyu has something to show. Each cameo is one painted
// pose (2.0: no vector Nyu, no props drawn in the app) with a movement of the whole figure; without
// animation it is the still pose. Hats and props need their own poses in the Nyu repo first.

const POSES: Record<CameoName, { pose: NyuPose; move: "rise" | "hop" | "sway" }> = {
  peek: { pose: "brief", move: "rise" },
  sent: { pose: "winkt", move: "hop" },
  archived: { pose: "box", move: "hop" },
  trashed: { pose: "winkt", move: "rise" },
  deleted: { pose: "traurig", move: "rise" },
  birthday: { pose: "jubelt", move: "hop" },
  friend: { pose: "froh", move: "hop" },
  photos: { pose: "glitzer", move: "rise" },
  night: { pose: "schlaeft", move: "sway" },
};

/** One cameo in its corner. Goes away by itself after its time; decorative only. */
export default function CameoView({ cameo }: { cameo: Cameo }) {
  const { id, duration } = cameo;
  useEffect(() => {
    const timer = window.setTimeout(() => finishNyu(id), duration);
    return () => window.clearTimeout(timer);
  }, [id, duration]);
  const { pose, move } = POSES[cameo.name];
  return (
    <div
      key={id}
      className={clsx("nyu-stage nyu-host", cameo.still && "nyu-stage-still")}
      data-cameo={cameo.name}
      style={{ "--nyu-cameo-ms": `${duration}ms` } as CSSProperties}
      aria-hidden
    >
      <Nyu pose={pose} className={`nyu-c-${move}`} />
    </div>
  );
}
