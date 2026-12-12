import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Avatar } from "./Avatar";

const fake = { getSenderPicture: vi.fn(async () => null), contacts: vi.fn(async () => []) };

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

describe("Avatar", () => {
  afterEach(() => cleanup());

  it("shows the UwUMail icon only for the server's own notice, not for its name or address", () => {
    const { container } = render(
      <QueryClientProvider client={new QueryClient()}>
        <Avatar address={{ name: "UwUMail", email: "postmaster@example.org" }} system />
        <Avatar address={{ name: "UwUMail", email: "postmaster@example.org" }} />
      </QueryClientProvider>,
    );
    const [icon, sender] = [...container.children];
    expect(icon!.getAttribute("src")).toMatch(/uwumail-app-icon\.svg$/);
    expect(icon!.getAttribute("aria-hidden")).toBe("true");
    expect(sender!.querySelector("img[src$='uwumail-app-icon.svg']")).toBeNull();
    expect(fake.getSenderPicture).toHaveBeenCalledTimes(1);
  });
});
