import { describe, expect, it } from "vitest";
import { isPlaceholder } from "./imageSizes";
import { BUILTIN_TRACKERS, blocksTrackers, matchesTracker, stripTrackers } from "./trackers";

// The same table as in UwUMail-Webmail and the server's trackers.rs.
describe("tracker patterns", () => {
  const extra = ["pixel.example.net", "news.example.org/t/"];
  const all = [...BUILTIN_TRACKERS, ...extra];

  it.each([
    "https://u1.ct.sendgrid.net/wf/open?upn=x",
    "https://links.shop.example/wf/open?upn=x",
    "https://shop.us1.list-manage.com/track/open.php?u=1",
    "https://mandrillapp.com/track/open.php?u=1",
    "https://a.r.us-east-1.awstrack.me/I0/0100/a",
    "https://click.e.shop.example/open.aspx?x",
    "https://t.sidekickopen01.com/e1t/o/5/a",
    "https://email.mg1.substack.com/o/eJx",
    "https://e.customeriomail.com/e/o/eyJ",
    "https://x.r.sh.d.sendibt3.com/tr/op/a",
    "https://pixel.example.net/a.gif",
    "https://a.pixel.example.net/b",
    "https://news.example.org/t/1.gif",
  ])("blocks %s", (url) => {
    expect(matchesTracker(url, all)).toBe(true);
  });

  it.each([
    "https://u1.ct.sendgrid.net/ls/click?upn=x",
    "https://shop.us1.list-manage.com/track/click?u=1",
    "https://a.r.us-east-1.awstrack.me/L0/https:%2F%2Fshop.example",
    "https://t.sidekickopen01.com/e1t/c/5/a",
    "https://cdn.shop.example/images/logo.png",
    "https://notpixel.example.net/a.gif",
    "https://news.example.org/tx/1.gif",
    "ftp://pixel.example.net/a",
  ])("leaves %s alone", (url) => {
    expect(matchesTracker(url, all)).toBe(false);
  });

  it("only takes the extra patterns where given", () => {
    expect(matchesTracker("https://pixel.example.net/a.gif", BUILTIN_TRACKERS)).toBe(false);
  });
});

describe("blocksTrackers", () => {
  const policy = (block: boolean, enforced = false) => ({ block, enforced, extra: [] });

  it("follows the server, on without one", () => {
    expect(blocksTrackers(null, "server")).toBe(true);
    expect(blocksTrackers(policy(false), "server")).toBe(false);
    expect(blocksTrackers(policy(true), "server")).toBe(true);
  });

  it("takes the person's choice unless the server enforces", () => {
    expect(blocksTrackers(policy(false), "on")).toBe(true);
    expect(blocksTrackers(policy(true), "off")).toBe(false);
    expect(blocksTrackers(null, "off")).toBe(false);
    expect(blocksTrackers(policy(false, true), "off")).toBe(true);
  });
});

describe("stripTrackers", () => {
  const remote = "https://cdn.shop.example/a.png";
  const stripped = (img: string) => stripTrackers(`<p>Hi</p>${img}`, []).count === 1;

  it.each([
    `<img src="${remote}" width="1" height="1">`,
    `<img src="${remote}" style="width:1px;height:1px">`,
    `<img src="${remote}" width="0">`,
    `<img src="${remote}" style="display:none">`,
    `<img src="${remote}" style="Visibility : Hidden !important">`,
    `<img src="${remote}" hidden>`,
    `<img srcset="${remote} 1x" width="1" height="1">`,
    `<img src="https://u1.ct.sendgrid.net/wf/open?upn=x">`,
  ])("takes out %s", (img) => {
    expect(stripped(img)).toBe(true);
  });

  it.each([
    `<img src="${remote}">`,
    `<img src="${remote}" width="1" height="20">`,
    `<img src="${remote}" style="display:none" width="600">`,
    `<img src="${remote}" style="opacity:0.5" width="1" height="20">`,
    `<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width="1" height="1">`,
    `<img src="cid:logo@shop.example" width="1" height="1">`,
  ])("keeps %s", (img) => {
    expect(stripped(img)).toBe(false);
  });

  it("swaps trackers for placeholders and keeps every element", () => {
    const html = `<p>Hi</p><img src="${remote}" width="600" height="200"><img src="https://pixel.example.net/o.gif" srcset="https://pixel.example.net/o2.gif 2x" loading="lazy">`;
    const { html: out, count } = stripTrackers(html, ["pixel.example.net"]);
    expect(count).toBe(1);
    const root = document.createElement("div");
    root.innerHTML = out;
    const images = root.querySelectorAll("img");
    expect(images).toHaveLength(2);
    expect(images[0]!.getAttribute("src")).toBe(remote);
    expect(isPlaceholder(images[1]!.getAttribute("src"))).toBe(true);
    expect(images[1]!.hasAttribute("srcset")).toBe(false);
    expect(images[1]!.hasAttribute("loading")).toBe(false);
  });

  it("returns the input itself when nothing matches", () => {
    const html = `<html><body><p>Hi</p><img src="${remote}"></body></html>`;
    expect(stripTrackers(html, [])).toEqual({ html, count: 0 });
  });
});
