import { beforeEach, describe, expect, it } from "vitest";
import { CAMEOS, finishSiaoU, playFirstSiaoU, playSiaoU, REDUCED_DURATION, useSiaoUCameo } from "./cameo";

const T0 = 1_000_000;

beforeEach(() => {
  useSiaoUCameo.setState({ current: null, played: {} });
});

const current = () => useSiaoUCameo.getState().current;

describe("playing a cameo", () => {
  it("plays with full movement for its time", () => {
    expect(playSiaoU("sent", { level: "full", now: T0 })).toBe(true);
    expect(current()).toMatchObject({ name: "sent", still: false, duration: CAMEOS.sent.duration });
    expect(current()!.until).toBe(T0 + CAMEOS.sent.duration);
  });

  it("stays away while SiaoU's animations are off", () => {
    expect(playSiaoU("sent", { level: "off", now: T0 })).toBe(false);
    expect(current()).toBeNull();
  });

  it("shows only the meaningful ones as a short still picture when reduced", () => {
    expect(playSiaoU("peek", { level: "reduced", now: T0 })).toBe(false);
    expect(playSiaoU("photos", { level: "reduced", now: T0 })).toBe(false);
    expect(playSiaoU("birthday", { level: "reduced", now: T0 })).toBe(true);
    expect(current()).toMatchObject({ name: "birthday", still: true, duration: REDUCED_DURATION });
  });

  it("waits for the cooldown of the same key", () => {
    expect(playSiaoU("peek", { level: "full", now: T0 })).toBe(true);
    expect(playSiaoU("peek", { level: "full", now: T0 + CAMEOS.peek.cooldown - 1 })).toBe(false);
    expect(playSiaoU("peek", { level: "full", now: T0 + CAMEOS.peek.cooldown })).toBe(true);
    // Another key of the same cameo counts on its own.
    expect(playSiaoU("friend", { level: "full", key: "friend:a@example.com", now: T0 + 20_000 })).toBe(true);
    expect(playSiaoU("friend", { level: "full", key: "friend:b@example.com", now: T0 + 40_000 })).toBe(true);
    expect(playSiaoU("friend", { level: "full", key: "friend:a@example.com", now: T0 + 60_000 })).toBe(false);
  });

  it("never lets a lesser one cut a more important one short, but replaces it once over", () => {
    playSiaoU("birthday", { level: "full", now: T0 });
    expect(playSiaoU("peek", { level: "full", now: T0 + 100 })).toBe(false);
    expect(playSiaoU("sent", { level: "full", now: T0 + 100 })).toBe(false);
    expect(current()!.name).toBe("birthday");
    expect(playSiaoU("sent", { level: "full", now: T0 + CAMEOS.birthday.duration })).toBe(true);
    // The same or a higher priority takes over at once.
    expect(playSiaoU("archived", { level: "full", now: T0 + CAMEOS.birthday.duration + 10 })).toBe(true);
    expect(current()!.name).toBe("archived");
  });

  it("plays the first choice that may play and keeps the hat", () => {
    playSiaoU("birthday", { level: "full", key: "birthday:leni", now: T0 });
    finishSiaoU(current()!.id);
    const played = playFirstSiaoU(
      [
        { name: "birthday", key: "birthday:leni" },
        { name: "peek", key: "peek", hat: "santa" },
      ],
      { level: "full", now: T0 + 5000 },
    );
    expect(played).toBe("peek");
    expect(current()).toMatchObject({ name: "peek", hat: "santa" });
    expect(playFirstSiaoU([{ name: "peek", key: "peek" }], { level: "off", now: T0 + 60_000 })).toBeNull();
  });

  it("finishes only the cameo it was asked to", () => {
    playSiaoU("sent", { level: "full", now: T0 });
    const first = current()!.id;
    playSiaoU("archived", { level: "full", now: T0 + 10 });
    finishSiaoU(first);
    expect(current()!.name).toBe("archived");
    finishSiaoU(current()!.id);
    expect(current()).toBeNull();
  });
});
