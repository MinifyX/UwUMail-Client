import { Nyu, type NyuPose } from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, type CSSProperties } from "react";
import { finishNyu, type Cameo, type CameoName, type Hat } from "./cameo";
import "./cameos.css";

// Loaded lazily by <NyuStage/> the first time Nyu has something to show. Each cameo is one painted
// pose (no vector Nyu, no props drawn in the app) with a movement of the whole figure; without
// animation it is the still pose. Hats and props are painted poses from the Nyu repo since Design 2.2.

const POSES: Record<CameoName, { pose: NyuPose; move: "rise" | "hop" | "sway" }> = {
  peek: { pose: "brief", move: "rise" },
  sent: { pose: "verschickt", move: "hop" },
  archived: { pose: "box", move: "hop" },
  trashed: { pose: "papierkorb", move: "rise" },
  deleted: { pose: "papierkorb", move: "rise" },
  birthday: { pose: "party", move: "hop" },
  friend: { pose: "freund", move: "hop" },
  photos: { pose: "kamera", move: "rise" },
  night: { pose: "nacht", move: "sway" },
};

/** A hat swaps in its own pose; the movement stays the cameo's. */
const HATS: Record<Hat, NyuPose> = { santa: "weihnacht", party: "party" };

/** One cameo in its corner. Goes away by itself after its time; decorative only. */
export default function CameoView({ cameo }: { cameo: Cameo }) {
  const { id, duration } = cameo;
  useEffect(() => {
    const timer = window.setTimeout(() => finishNyu(id), duration);
    return () => window.clearTimeout(timer);
  }, [id, duration]);
  const { move } = POSES[cameo.name];
  const pose = cameo.hat ? HATS[cameo.hat] : POSES[cameo.name].pose;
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
