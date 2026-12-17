import { useState } from "react";
import { backend } from "@/backend/backend";
import { toast } from "@/state/toasts";

/** Restarts into the downloaded update; shared by Nyu's hint and the settings. */
export function useRestartIntoUpdate() {
  const [restarting, setRestarting] = useState(false);
  const restart = async () => {
    setRestarting(true);
    try {
      await backend().installUpdate();
    } catch (reason) {
      setRestarting(false);
      toast(reason instanceof Error ? reason.message : String(reason), "error");
    }
  };
  return { restarting, restart };
}
