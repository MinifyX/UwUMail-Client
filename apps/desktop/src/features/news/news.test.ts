import { describe, expect, it } from "vitest";
import type { NewsSource } from "@/backend/types";
import { createdId, groupSources, NewsError, splitWords, viewFilter, webLink, withPictures } from "./news";

const source = (id: string, folder: string | null, position: number) => ({ id, folder, position }) as NewsSource;

describe("News helpers", () => {
  it("group sources: loose ones first, then folders by name", () => {
    const groups = groupSources([
      source("a", "Tech", 2),
      source("b", null, 1),
      source("c", "Animals", 0),
      source("d", "Tech", 0),
    ]);
    expect(groups.map((g) => [g.folder, g.sources.map((s) => s.id)])).toEqual([
      [null, ["b"]],
      ["Animals", ["c"]],
      ["Tech", ["d", "a"]],
    ]);
  });

  it("swap proxied pictures for loaded ones and drop every other address", () => {
    const html =
      '<p><img src="/jmap/image/a1?url=x"><img src="https://tracker.example.com/p.gif"><img src="/jmap/image/a1?url=y"></p>';
    const out = withPictures(html, new Map([["/jmap/image/a1?url=x", "data:image/png;base64,AA"]]));
    expect(out).toBe('<p><img src="data:image/png;base64,AA" style="max-width: 100%; height: auto;"></p>');
  });

  it("turn refused creates into errors", () => {
    expect(createdId({ created: { s: { id: "ns1" } } }, "s")).toBe("ns1");
    expect(() => createdId({ notCreated: { s: { type: "multipleFeeds", feeds: [] } } }, "s")).toThrow(NewsError);
  });

  it("filter views and split words", () => {
    expect(viewFilter({ kind: "collection", id: "nc1" })).toEqual({ collectionId: "nc1" });
    expect(viewFilter({ kind: "unread" })).toEqual({ isUnread: true });
    expect(splitWords("rust, linux\n , ")).toEqual(["rust", "linux"]);
  });

  it("web link: only http(s) with a host can be shared", () => {
    expect(webLink("https://example.com/a")).toBe("https://example.com/a");
    expect(webLink("http://example.org")).toBe("http://example.org/");
    for (const bad of [
      "javascript:alert(1)",
      "file:///etc/passwd",
      "data:text/html,x",
      "http://",
      "nonsense",
      "",
      null,
    ]) {
      expect(webLink(bad)).toBeNull();
    }
  });
});
