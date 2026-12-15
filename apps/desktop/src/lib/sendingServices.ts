import services from "../../../../crates/uwumail-core/src/sending-services.txt?raw";

/** Services shops send through, the same list the engine's pictures use. */
const SERVICES = services
  .split("\n")
  .map((line) => line.trim())
  .filter((line) => line && !line.startsWith("#"));

/** Whether an address is at a sending service: its own logo never stands for the shops it sends for. */
export function isSendingService(email: string): boolean {
  const host = email.trim().toLowerCase().split("@")[1]?.replace(/\.$/, "") ?? "";
  return SERVICES.some((service) => host === service || host.endsWith(`.${service}`));
}
