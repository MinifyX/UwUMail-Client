import { describe, expect, it } from "vitest";
import {
  emptyRuleSet,
  isForwardAddress,
  newRule,
  parseRulesScript,
  ruleMatchesMessage,
  rulesToSieve,
  validateRule,
  type MailRule,
  type RuleSet,
} from "./sieveRules";

function rule(patch: Partial<MailRule>): MailRule {
  return { ...newRule(), id: "r1", name: "Rule", actions: [{ type: "markRead" }], ...patch };
}

const set = (...rules: MailRule[]): RuleSet => ({ v: 1, rules });

/** The Sieve part of a script, without the two comment lines on top. */
function body(script: string): string {
  return script.split("\n").slice(2).join("\n");
}

describe("labels in rules", () => {
  const labelled = rule({
    name: "Shop",
    match: "any",
    conditions: [
      { field: "label", op: "is", value: "rechnungen" },
      { field: "label", op: "isNot", value: "newsletter" },
    ],
    actions: [
      { type: "label", keyword: "orders-shipping", name: "Orders & shipping" },
      { type: "label", keyword: "travel", name: "Travel" },
    ],
  });

  it("sets labels as keyword flags and asks for them as header or flag", () => {
    expect(body(rulesToSieve(set(labelled)))).toBe(
      [
        'require ["imap4flags"];',
        "",
        "# Shop",
        'if anyof (anyof (header :is "X-UUMail-Label" "rechnungen", hasflag "rechnungen"), not anyof (header :is "X-UUMail-Label" "newsletter", hasflag "newsletter")) {',
        '    addflag "orders-shipping";',
        '    addflag "travel";',
        "}",
        "",
      ].join("\n"),
    );
  });

  it("needs imap4flags for a label condition alone", () => {
    const script = rulesToSieve(
      set(
        rule({
          conditions: [{ field: "label", op: "is", value: "travel" }],
          actions: [{ type: "forward", address: "a@b.example", keepCopy: false }],
        }),
      ),
    );
    expect(body(script)).toMatch(/^require \["imap4flags"\];/);
  });

  it("reads them back", () => {
    expect(parseRulesScript(rulesToSieve(set(labelled)))).toEqual({ kind: "rules", set: set(labelled) });
  });

  it("wants a label that can be a keyword, and only has or hasn't as the comparison", () => {
    const kinds = (candidate: MailRule) => validateRule(candidate).map((problem) => problem.kind);
    expect(kinds(labelled)).toEqual([]);
    expect(kinds(rule({ conditions: [], actions: [{ type: "label", keyword: "", name: "" }] }))).toEqual(["noLabel"]);
    expect(kinds(rule({ conditions: [{ field: "label", op: "is", value: "Not A Keyword" }] }))).toEqual(["emptyValue"]);
    const script = rulesToSieve(set(labelled)).replace('"op":"isNot"', '"op":"contains"');
    expect(parseRulesScript(script).kind).toBe("foreign");
  });
});

describe("rulesToSieve", () => {
  it("writes the documented layout for a rule with every kind of action", () => {
    const script = rulesToSieve(
      set(
        rule({
          name: "Boss",
          conditions: [{ field: "from", op: "contains", value: "boss@example.com" }],
          actions: [
            { type: "move", mailboxId: "M12", mailboxName: "Work/Boss" },
            { type: "forward", address: "me@example.org", keepCopy: true },
            { type: "markRead" },
          ],
          stop: true,
        }),
      ),
    );
    const lines = script.split("\n");
    // The header is human-readable only; its exact wording may change with the server.
    expect(lines[0]).toMatch(/^# Mail rules managed by UUMail/);
    expect(lines[1]!.startsWith('# uumail-rules: {"v":1,"rules":[')).toBe(true);
    expect(body(script)).toBe(
      [
        'require ["fileinto", "imap4flags", "mailboxid", "copy"];',
        "",
        "# Boss",
        'if allof (header :contains "from" "boss@example.com") {',
        '    addflag "\\\\Seen";',
        '    redirect :copy "me@example.org";',
        '    fileinto :mailboxid "M12" "Work/Boss";',
        "    stop;",
        "}",
        "",
      ].join("\n"),
    );
  });

  it("files into the server mailbox id when one is known, not the local folder id", () => {
    // A JMAP account's Folder.path is the mailbox id; the local folder id means nothing to the server
    // and the rule is dropped without an error.
    const script = rulesToSieve(
      set(
        rule({
          conditions: [{ field: "from", op: "endsWith", value: "@github.com" }],
          actions: [
            { type: "move", mailboxId: "9f1c2b4e-0000-4000-8000-000000000001", mailboxName: "i", remoteId: "i" },
          ],
          stop: true,
        }),
      ),
    );
    expect(body(script)).toContain('fileinto :mailboxid "i" "i";');
    expect(body(script)).not.toContain("9f1c2b4e");
    expect(JSON.parse(script.split("\n")[1]!.slice("# uumail-rules: ".length)).rules[0].actions[0]).toMatchObject({
      mailboxId: "9f1c2b4e-0000-4000-8000-000000000001",
      remoteId: "i",
    });
  });

  it("requires only the extensions that are used, and nothing for an empty set", () => {
    expect(body(rulesToSieve(emptyRuleSet()))).toBe("");
    expect(body(rulesToSieve(set(rule({ actions: [{ type: "flag" }] }))))).toMatch(/^require \["imap4flags"\];\n/);
    expect(
      body(rulesToSieve(set(rule({ actions: [{ type: "forward", address: "a@b.example", keepCopy: false }] })))),
    ).toMatch(/^\n# Rule\n/);
  });

  it("emits flags first, then the redirect, then the folder, whatever order they were added in", () => {
    const script = rulesToSieve(
      set(
        rule({
          conditions: [],
          actions: [
            { type: "trash", mailboxId: "T", mailboxName: "Trash" },
            { type: "flag" },
            { type: "forward", address: "x@y.example", keepCopy: false },
            { type: "markRead" },
          ],
        }),
      ),
    );
    expect(script).toContain(
      [
        "if true {",
        '    addflag "\\\\Seen";',
        '    addflag "\\\\Flagged";',
        '    redirect "x@y.example";',
        '    fileinto :mailboxid "T" "Trash";',
        "}",
      ].join("\n"),
    );
  });

  it("maps every field and operator to its test", () => {
    const script = rulesToSieve(
      set(
        rule({
          match: "any",
          conditions: [
            { field: "to", op: "is", value: "me@example.org" },
            { field: "toOrCc", op: "isNot", value: "team@example.org" },
            { field: "cc", op: "notContains", value: "noise" },
            { field: "subject", op: "is", value: "Hello" },
            { field: "listId", op: "startsWith", value: "dev" },
            { field: "subject", op: "endsWith", value: "!" },
          ],
        }),
      ),
    );
    expect(script).toContain(
      "if anyof (" +
        [
          'address :is :all "to" "me@example.org"',
          'not address :is :all ["to", "cc"] "team@example.org"',
          'not header :contains "cc" "noise"',
          'header :is "subject" "Hello"',
          'header :matches "list-id" "dev*"',
          'header :matches "subject" "*!"',
        ].join(", ") +
        ") {",
    );
  });

  it("escapes quotes and backslashes and strips line breaks from every string", () => {
    const script = rulesToSieve(
      set(
        rule({
          name: 'Evil\n} discard; # "name"',
          conditions: [{ field: "subject", op: "contains", value: 'say "hi" \\ bye\r\n' }],
          actions: [{ type: "move", mailboxId: 'M"1', mailboxName: "A\\B\nC" }],
        }),
      ),
    );
    expect(script).toContain('# Evil} discard; # "name"\n');
    expect(script).toContain('header :contains "subject" "say \\"hi\\" \\\\ bye"');
    expect(script).toContain('fileinto :mailboxid "M\\"1" "A\\\\BC";');
    // Nothing a name smuggled in became a command of its own.
    expect(script.split("\n").filter((line) => line.trimStart().startsWith("discard"))).toEqual([]);
  });

  it("treats wildcards in startsWith and endsWith as literal characters", () => {
    const script = rulesToSieve(
      set(
        rule({
          conditions: [
            { field: "subject", op: "startsWith", value: "50% *off?" },
            { field: "subject", op: "endsWith", value: "a\\b" },
          ],
        }),
      ),
    );
    // :matches sees 50% \*off\?* and *a\\b; the Sieve string doubles every backslash once more.
    expect(script).toContain('header :matches "subject" "50% \\\\*off\\\\?*"');
    expect(script).toContain('header :matches "subject" "*a\\\\\\\\b"');
  });

  /**
   * The bug this is here for: "Sender ends with @shop.example" became
   * `header :matches "from" "*@shop.example"`, which never matches `Shop <news@shop.example>`
   * because of the closing bracket. It only showed when a real server filtered delivered mail.
   */
  it("compares the bare address for starts and ends with on address fields", () => {
    const script = rulesToSieve(
      set(
        rule({
          conditions: [
            { field: "from", op: "endsWith", value: "@shop.example" },
            { field: "to", op: "startsWith", value: "team-" },
            { field: "cc", op: "endsWith", value: "*.example" },
            { field: "toOrCc", op: "startsWith", value: "me@" },
          ],
        }),
      ),
    );
    expect(script).toContain(
      "if allof (" +
        [
          'address :matches :all "from" "*@shop.example"',
          'address :matches :all "to" "team-*"',
          'address :matches :all "cc" "*\\\\*.example"',
          'address :matches :all ["to", "cc"] "me@*"',
        ].join(", ") +
        ") {",
    );
    expect(script).not.toContain('header :matches "from"');
  });

  it("leaves disabled rules out of the Sieve but keeps them in the data line", () => {
    const script = rulesToSieve(set(rule({ name: "Off", enabled: false, actions: [{ type: "flag" }] })));
    expect(body(script)).toBe("");
    expect(script).toContain('"name":"Off"');
  });
});

describe("parseRulesScript", () => {
  const sample = set(
    rule({
      id: "a",
      name: "Newsletters",
      match: "any",
      conditions: [
        { field: "listId", op: "contains", value: "news" },
        { field: "from", op: "endsWith", value: "@shop.example" },
      ],
      actions: [{ type: "move", mailboxId: "M3", mailboxName: "Reading/News" }, { type: "markRead" }],
      stop: true,
    }),
    rule({ id: "b", name: "Paused", enabled: false }),
    rule({
      id: "c",
      name: "Forward invoices",
      conditions: [{ field: "subject", op: "contains", value: 'Invoice "2026"' }],
      actions: [{ type: "forward", address: "books@example.org", keepCopy: true }],
    }),
  );

  it("reads back exactly what it wrote", () => {
    expect(parseRulesScript(rulesToSieve(sample))).toEqual({ kind: "rules", set: sample });
  });

  it("doesn't mind CRLF line endings or trailing whitespace", () => {
    const crlf = rulesToSieve(sample).replace(/\n/g, "  \r\n");
    expect(parseRulesScript(crlf)).toEqual({ kind: "rules", set: sample });
  });

  it("reads an empty rule set", () => {
    expect(parseRulesScript(rulesToSieve(emptyRuleSet()))).toEqual({ kind: "rules", set: emptyRuleSet() });
  });

  it("returns the cleaned rules when a name held a line break", () => {
    const parsed = parseRulesScript(rulesToSieve(set(rule({ name: "Two\nLines" }))));
    expect(parsed.kind === "rules" && parsed.set.rules[0]!.name).toBe("TwoLines");
  });

  it("calls a script edited by hand foreign", () => {
    const edited = rulesToSieve(sample).replace("stop;", "discard;");
    expect(parseRulesScript(edited)).toEqual({ kind: "foreign", text: edited });
  });

  it("calls a script without the data line foreign", () => {
    const text = 'require ["fileinto"];\nif header :contains "subject" "x" { fileinto "X"; }\n';
    expect(parseRulesScript(text)).toEqual({ kind: "foreign", text });
  });

  it("calls a data line that doesn't match the Sieve foreign", () => {
    const script = rulesToSieve(sample);
    const tampered = script.replace('"name":"Newsletters"', '"name":"Other"');
    expect(parseRulesScript(tampered).kind).toBe("foreign");
  });

  it("calls broken or unexpected JSON foreign instead of throwing", () => {
    const withData = (data: string) => `# uumail-rules: ${data}\n`;
    expect(parseRulesScript(withData("{not json")).kind).toBe("foreign");
    expect(parseRulesScript(withData('{"v":2,"rules":[]}')).kind).toBe("foreign");
    expect(parseRulesScript(withData('{"v":1,"rules":[{"id":"x"}]}')).kind).toBe("foreign");
    expect(
      parseRulesScript(
        withData(
          '{"v":1,"rules":[{"id":"x","name":"n","enabled":true,"match":"all","conditions":[],"actions":[{"type":"discard"}],"stop":false}]}',
        ),
      ).kind,
    ).toBe("foreign");
  });
});

describe("validateRule", () => {
  it("accepts a complete rule", () => {
    expect(
      validateRule(
        rule({
          conditions: [{ field: "from", op: "contains", value: "x" }],
          actions: [{ type: "forward", address: "a@b.example", keepCopy: false }],
        }),
      ),
    ).toEqual([]);
  });

  it("names every problem", () => {
    const problems = validateRule(
      rule({
        name: " ",
        conditions: [{ field: "from", op: "contains", value: "" }],
        actions: [
          { type: "move", mailboxId: "", mailboxName: "" },
          { type: "trash", mailboxId: "T", mailboxName: "Trash" },
          { type: "forward", address: "not an address", keepCopy: false },
          { type: "forward", address: "a@b.example", keepCopy: false },
        ],
      }),
    );
    expect(problems).toEqual([
      { kind: "noName" },
      { kind: "emptyValue", condition: 0 },
      { kind: "noFolder", action: 0 },
      { kind: "badAddress", action: 2 },
      { kind: "tooManyForwards" },
      { kind: "tooManyFolders" },
    ]);
    expect(validateRule(rule({ actions: [] }))).toEqual([{ kind: "emptyValue", condition: 0 }, { kind: "noActions" }]);
  });
});

describe("isForwardAddress", () => {
  it("takes plain addresses only", () => {
    expect(isForwardAddress("me@example.org")).toBe(true);
    expect(isForwardAddress(" me@example.org ")).toBe(true);
    for (const bad of [
      "me",
      "me@example",
      "a b@example.org",
      'a"@example.org',
      "a@b.example, c@d.example",
      "<a@b.example>",
    ]) {
      expect(isForwardAddress(bad)).toBe(false);
    }
  });
});

describe("newRule", () => {
  it("hands out a fresh id every time", () => {
    expect(newRule().id).not.toBe(newRule().id);
  });
});

describe("ruleMatchesMessage (retroactive run)", () => {
  const message = {
    from: ["sender@example.com"],
    to: ["me@freelamp.com"],
    cc: [],
    subject: "Invoice 1234 is ready",
    listId: "",
    keywords: ["invoices"],
  };
  const match = (conditions: MailRule["conditions"], match: MailRule["match"] = "all") =>
    ruleMatchesMessage(rule({ conditions, match }), message);

  it("matches sender and subject with the same operations as Sieve", () => {
    expect(match([{ field: "from", op: "is", value: "sender@example.com" }])).toBe(true);
    expect(match([{ field: "from", op: "is", value: "SENDER@example.com" }])).toBe(true);
    expect(match([{ field: "from", op: "isNot", value: "other@example.com" }])).toBe(true);
    expect(match([{ field: "from", op: "contains", value: "example.com" }])).toBe(true);
    expect(match([{ field: "subject", op: "startsWith", value: "invoice" }])).toBe(true);
    expect(match([{ field: "subject", op: "endsWith", value: "ready" }])).toBe(true);
    expect(match([{ field: "subject", op: "notContains", value: "spam" }])).toBe(true);
    expect(match([{ field: "subject", op: "contains", value: "missing" }])).toBe(false);
  });

  it("honours match-any and disabled rules", () => {
    expect(
      match(
        [
          { field: "from", op: "is", value: "nobody@example.com" },
          { field: "subject", op: "contains", value: "Invoice" },
        ],
        "any",
      ),
    ).toBe(true);
    expect(
      ruleMatchesMessage(
        rule({ enabled: false, conditions: [{ field: "from", op: "is", value: "sender@example.com" }] }),
        message,
      ),
    ).toBe(false);
  });

  it("matches a label keyword for rules that use one", () => {
    expect(match([{ field: "label", op: "is", value: "invoices" }])).toBe(true);
    expect(match([{ field: "label", op: "isNot", value: "invoices" }])).toBe(false);
  });

  it("an empty condition set matches every message", () => {
    expect(match([])).toBe(true);
  });
});

describe("parseRulesScript with a reworded header", () => {
  it("still reads the rules when the server changes the human-readable header line", () => {
    const set: RuleSet = {
      v: 1,
      rules: [
        {
          id: "r1",
          name: "LinkedIn",
          enabled: true,
          match: "all",
          conditions: [{ field: "from", op: "endsWith", value: "@linkedin.com" }],
          actions: [{ type: "move", mailboxId: "h", mailboxName: "LinkedIn" }],
          stop: true,
        },
      ],
    };
    const script = rulesToSieve(set).replace(
      /^# Mail rules managed by UUMail.*$/m,
      "# Mail rules managed by UUMail. Edits made outside UUMail switch it to text mode.",
    );
    expect(parseRulesScript(script)).toEqual({ kind: "rules", set });
  });
});
