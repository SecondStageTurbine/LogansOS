#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Test-weakening guard (step S16 of Plans/PLAN-2026-12-02-robustness-survey.md).

AI-written changes can reach green by cutting corners that ordinary tests don't
see: a test ignored, an assert dropped, a time limit raised, a check made
non-blocking. This script reads a PR's diff and flags each of those. A flagged
file passes only if the PR body names it under a "Weakened:" heading, with the
reason. Silent weakening fails the check.

Usage:
  check-test-weakening.py BASE HEAD [--body FILE]   # check a diff
  check-test-weakening.py --self-test               # run the KATs below

Exit 0: nothing flagged, or every flagged file is named. Exit 1: unexplained
weakening. Exit 2: usage error.
"""

import re
import subprocess
import sys

# Paths never checked: vendored code, and this guard's own file.
SKIP_PREFIXES = ("third_party/",)
SKIP_FILES = ("scripts/check-test-weakening.py", ".github/workflows/test-weakening.yml")
CODE_SUFFIXES = (".rs", ".yml", ".yaml", ".toml", ".sh", ".py", ".ps1")

# Patterns flagged when they appear on an added line, each in the languages
# where it means weakening (in Rust, `|| true` is just an expression).
RUST = (".rs",)
SHELLISH = (".sh", ".yml", ".yaml", ".ps1")
ADDED = [
    # A bare #[ignore]; one with its reason inline (#[ignore = "..."]) is a notice.
    ("ignored-test", re.compile(r"#\[\s*ignore\s*\]"), RUST),
    ("ignored-test-with-reason", re.compile(r"#\[\s*ignore\s*="), RUST),
    # A crate-wide allow is an error; an item-level allow is a notice.
    ("crate-lint-allow", re.compile(r"#!\[\s*allow\s*\("), RUST),
    ("lint-allow", re.compile(r"#\[\s*allow\s*\("), RUST),
    ("non-blocking", re.compile(r"\bcontinue-on-error\s*:\s*true\b"), (".yml", ".yaml")),
    ("error-swallowed", re.compile(r"\|\|\s*true\b"), SHELLISH),
    ("skip-ci", re.compile(r"\[skip ci\]", re.I), SHELLISH),
]


def code_lines(path, lines):
    """The lines with comments removed. Rust: `//` to end of line and `/* ... */`
    (nested, as Rust allows; the depth is carried across the file's lines in diff
    order), never inside a string or char literal. Elsewhere: a leading `#`."""
    if not path.endswith(".rs"):
        return [l for l in lines if not l.strip().startswith("#")]
    out, depth = [], 0
    for line in lines:
        code, i, n = [], 0, len(line)
        while i < n:
            if depth:
                if line.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif line.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
                continue
            if line.startswith("/*", i):
                depth, i = 1, i + 2
                continue
            if line.startswith("//", i):
                break
            m = re.compile(r'b?r(#*)"').match(line, i)
            if m and (i == 0 or not (line[i - 1].isalnum() or line[i - 1] == "_")):
                end = line.find('"' + m.group(1), m.end())
                j = n if end < 0 else end + 1 + len(m.group(1))
                code.append(line[i:j]); i = j
                continue
            if line[i] == '"':
                j = i + 1
                while j < n and line[j] != '"':
                    j += 2 if line[j] == "\\" else 1
                j = min(j + 1, n)
                code.append(line[i:j]); i = j
                continue
            m = re.compile(r"'(?:\\.[^']*|[^'\\])'").match(line, i)
            if m:
                code.append(m.group(0)); i = m.end()
                continue
            code.append(line[i]); i += 1
        text = "".join(code)
        if text.strip():
            out.append(text)
    return out


# Kinds reported for the reviewer (S17) but never failing the check: they are
# common and usually benign (feature-gated code), or already carry a reason.
NOTICE_KINDS = {"ignored-test-with-reason", "lint-allow"}
# Lines whose numbers may only go down without a reason.
LIMIT_WORDS = re.compile(r"timeout|budget|limit|deadline|max_|_max\b|retries|retry", re.I)
NUMBER = re.compile(r"\d+(?:\.\d+)?")
ASSERT = re.compile(r"\b(?:debug_)?assert(?:_eq|_ne|_matches)?!|\bassert\b")
TEST_ATTR = re.compile(r"#\[\s*(?:tokio::)?test\b")


def skipped(path):
    return path.startswith(SKIP_PREFIXES) or path in SKIP_FILES or not path.endswith(CODE_SUFFIXES)


def parse_diff(text):
    """{path: [(sign, line)]} from a unified diff; sign is '+' or '-'.

    File headers are only read between a "diff --git" line and the first hunk,
    so a removed line that itself starts with "--" is not taken for a header.
    """
    files, cur, in_header = {}, None, True
    for raw in text.splitlines():
        if raw.startswith("diff --git "):
            in_header, cur = True, None
            continue
        if in_header:
            if raw.startswith("--- ") and raw[4:] != "/dev/null":
                p = raw[4:]
                cur = p[2:] if p.startswith("a/") else p
            elif raw.startswith("+++ ") and raw[4:] != "/dev/null":
                p = raw[4:]
                cur = p[2:] if p.startswith("b/") else p
            elif raw.startswith("@@"):
                in_header = False
                if cur is not None:
                    files.setdefault(cur, [])
            continue
        if raw.startswith("@@"):
            continue
        if cur is None:
            continue
        if raw.startswith("+"):
            files[cur].append(("+", raw[1:]))
        elif raw.startswith("-"):
            files[cur].append(("-", raw[1:]))
    return files


def numbers(line):
    return [float(n) for n in NUMBER.findall(line)]


def findings(diff_text):
    """[(path, kind, detail)] for every weakening in the diff."""
    out = []
    for path, lines in parse_diff(diff_text).items():
        if skipped(path):
            continue
        added = code_lines(path, [l for s, l in lines if s == "+"])
        removed = code_lines(path, [l for s, l in lines if s == "-"])
        for line in added:
            for kind, pat, langs in ADDED:
                if path.endswith(langs) and pat.search(line):
                    out.append((path, kind, line.strip()))
        # Fewer asserts or fewer tests than before, in this file.
        a_add = sum(len(ASSERT.findall(l)) for l in added)
        a_rem = sum(len(ASSERT.findall(l)) for l in removed)
        if a_rem > a_add:
            out.append((path, "asserts-removed", f"{a_rem - a_add} fewer assert(s)"))
        t_add = sum(bool(TEST_ATTR.search(l)) for l in added)
        t_rem = sum(bool(TEST_ATTR.search(l)) for l in removed)
        if t_rem > t_add:
            out.append((path, "tests-removed", f"{t_rem - t_add} fewer #[test](s)"))
        # A limit line replaced by the same line with a bigger number.
        for old in removed:
            if not LIMIT_WORDS.search(old):
                continue
            shape = NUMBER.sub("#", old.strip())
            for new in added:
                if NUMBER.sub("#", new.strip()) == shape:
                    o, n = numbers(old), numbers(new)
                    if len(o) == len(n) and any(b > a for a, b in zip(o, n)):
                        out.append((path, "limit-raised", f"{old.strip()}  ->  {new.strip()}"))
    return out


def named_in_body(body):
    """The text of the PR body's "Weakened:" section, up to the next heading: a
    `#` heading, or a line that is only bold text (`**Tests**`, `**Tests:**`)."""
    m = re.search(r"^\s*(?:#+\s*)?\**Weakened:?\**:?(.*?)(?=^\s*#+\s|^\s*\*\*[^*\n]+\*\*\s*$|\Z)",
                  body, re.M | re.S | re.I)
    return m.group(0) if m else ""


def names(section, path):
    """True if `path` appears in the section as a whole path, not inside a longer one."""
    return re.search(r"(?<![\w./-])" + re.escape(path) + r"(?![\w/-]|\.\w)", section) is not None


def unexplained(found, body):
    section = named_in_body(body)
    return [f for f in found if f[1] not in NOTICE_KINDS and not names(section, f[0])]


def main(argv):
    if argv[1:] == ["--self-test"]:
        return self_test()
    if len(argv) < 3:
        print(__doc__)
        return 2
    base, head = argv[1], argv[2]
    body = ""
    if "--body" in argv:
        with open(argv[argv.index("--body") + 1], encoding="utf-8") as f:
            body = f.read()
    diff = subprocess.run(
        ["git", "diff", "-U0", "--no-color", f"{base}...{head}"],
        check=True, capture_output=True,
    ).stdout.decode("utf-8", errors="replace")
    found = findings(diff)
    bad = unexplained(found, body)
    for path, kind, detail in found:
        level = "error" if (path, kind, detail) in bad else "notice"
        print(f"::{level} file={path},title=test weakening ({kind})::{detail}")
    if bad:
        print(f"{len(bad)} unexplained weakening(s). Name each file under a 'Weakened:' heading in the PR body, "
              "with the reason, or undo it.")
        return 1
    print(f"test-weakening guard: {len(found)} flagged, all named" if found else "test-weakening guard: clean")
    return 0


# ---- KATs: one hand-written diff per pattern, plus the passes. ----

def _diff(path, removed=(), added=()):
    lines = [f"diff --git a/{path} b/{path}", f"--- a/{path}", f"+++ b/{path}", "@@ -1 +1 @@"]
    lines += [f"-{l}" for l in removed] + [f"+{l}" for l in added]
    return "\n".join(lines) + "\n"


def self_test():
    cases = [
        ("ignored test", _diff("tools/x/src/a.rs", added=["    #[ignore]"]), "ignored-test"),
        ("lint allow", _diff("kernel/src/a.rs", added=["#[allow(dead_code)]"]), "lint-allow"),
        ("crate allow", _diff("kernel/src/lib.rs", added=["#![allow(unused)]"]), "crate-lint-allow"),
        ("ignore with reason", _diff("tools/x/src/a.rs", added=['#[ignore = "a report, not a check"]']),
         "ignored-test-with-reason"),
        ("non-blocking", _diff(".github/workflows/ci.yml", added=["        continue-on-error: true"]), "non-blocking"),
        ("swallowed", _diff("scripts/x.sh", added=["cargo test || true"]), "error-swallowed"),
        ("skip ci", _diff("scripts/release.sh", added=['git commit -m "bump [skip ci]"']), "skip-ci"),
        ("assert dropped", _diff("kernel/src/a.rs", removed=["    assert_eq!(a, b);"]), "asserts-removed"),
        ("test deleted", _diff("tools/x/src/t.rs", removed=["#[test]", "fn t() {}"]), "tests-removed"),
        ("timeout raised", _diff(".github/workflows/ci.yml", removed=["    timeout-minutes: 60"],
                                 added=["    timeout-minutes: 90"]), "limit-raised"),
        ("file deleted", "diff --git a/tools/x/src/t.rs b/tools/x/src/t.rs\ndeleted file mode 100644\n"
                         "--- a/tools/x/src/t.rs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-#[test]\n-fn t() {}\n", "tests-removed"),
        ("budget raised", _diff("tools/xtask/src/main.rs", removed=["const SCENARIO_BUDGET_S: u64 = 180;"],
                                added=["const SCENARIO_BUDGET_S: u64 = 240;"]), "limit-raised"),
    ]
    ok = True
    for name, diff, kind in cases:
        got = [k for _, k, _ in findings(diff)]
        if kind not in got:
            print(f"FAIL {name}: expected {kind}, got {got}")
            ok = False
    clean = [
        ("timeout lowered", _diff(".github/workflows/ci.yml", removed=["    timeout-minutes: 90"],
                                  added=["    timeout-minutes: 60"])),
        ("assert moved", _diff("kernel/src/a.rs", removed=["    assert!(x);"], added=["        assert!(x);"])),
        ("vendored", _diff("third_party/foo/src/a.rs", added=["#[allow(unused)]"])),
        ("docs", _diff("docs/a.md", added=["|| true and #[ignore] in prose"])),
        ("rust or-true", _diff("kernel/src/a.rs", added=["    let ok = seen || true;"])),
        ("yaml comment", _diff(".github/workflows/ci.yml", added=["  # a step may use continue-on-error: true || true"])),
        ("rust comment", _diff("kernel/src/a.rs", added=["    // #[ignore] was here", "    // assert!(x) is checked above"])),
        ("comment assert removed", _diff("kernel/src/a.rs", removed=["    // assert!(x);"])),
        ("rust block comment", _diff("kernel/src/lib.rs", added=["/* #[ignore] */", "/* a", "   #![allow(unused)]", "*/"])),
        ("block comment assert removed", _diff("kernel/src/a.rs", removed=["/*", "    assert!(x);", "*/"])),
        ("nested block comment", _diff("kernel/src/a.rs", added=["/* outer /* inner */", "#[ignore]", "*/"])),
        ("comment markers in strings", _diff("kernel/src/a.rs", added=['let u = "http://x"; let q = \'"\';', "#[test]"])),
        ("new test", _diff("tools/x/src/t.rs", added=["#[test]", "fn t() { assert!(true); }"])),
    ]
    for name, diff in clean:
        got = findings(diff)
        if got:
            print(f"FAIL {name}: expected clean, got {got}")
            ok = False
    found = findings(_diff("tools/x/src/a.rs", added=["#[ignore]"]))
    if unexplained(found, "## Weakened:\n- `tools/x/src/a.rs`: flaky on hosted runners, OT-999\n") != []:
        print("FAIL a named file should pass")
        ok = False
    if unexplained(found, "## Summary\nNothing to see.\n") != found:
        print("FAIL an unnamed file should fail")
        ok = False
    if unexplained(found, "## Weakened:\n- `other.rs`\n## Tests\n`tools/x/src/a.rs` passes\n") != found:
        print("FAIL a file named only outside the Weakened section should fail")
        ok = False
    if unexplained(found, "## Weakened:\n- `other.rs`\n**Tests**\n- `tools/x/src/a.rs`\n") != found:
        print("FAIL a bold heading should end the Weakened section")
        ok = False
    sh = findings(_diff("scripts/check.sh", added=["false || true"]))
    if unexplained(sh, "## Weakened:\n- `docs/scripts/check.sh`: unrelated\n") != sh:
        print("FAIL a longer path containing the file's path should not name it")
        ok = False
    if unexplained(sh, "**Weakened:**\n- scripts/check.sh: a report, not a check.\n") != []:
        print("FAIL a bare path ending in punctuation should name the file")
        ok = False
    if unexplained(sh, "## Weakened:\n- `scripts/check.sh.bak`: unrelated backup\n") != sh:
        print("FAIL a path with a longer extension should not name the file")
        ok = False
    if unexplained(sh, "## Weakened:\n- The report step in scripts/check.sh.\n") != []:
        print("FAIL a path ending a sentence should name the file")
        ok = False
    for name, line in [("// in a string", '    let url = "https://example.org"; assert!(ok);'),
                       ("/* in a string", '    let p = "/*"; assert!(ok);'),
                       ("raw string", '    let r = r#"a // b"#; assert!(ok);'),
                       ("escaped quote", r'    let e = "a\" // b"; assert!(ok);'),
                       ("quote char", r"""    let c = '"'; let u = "//"; assert!(ok);""")]:
        got = findings(_diff("kernel/src/a.rs", removed=[line]))
        if "asserts-removed" not in [k for _, k, _ in got]:
            print(f"FAIL a removed assert with {name} should be counted")
            ok = False
    still = findings(_diff("kernel/src/a.rs", added=["let a = 1; /* note */ #[ignore]"]))
    if "ignored-test" not in [k for _, k, _ in still]:
        print("FAIL code after a closed block comment should still be checked")
        ok = False
    notice = findings(_diff("kernel/src/a.rs", added=["#[allow(dead_code)]", '#[ignore = "report"]']))
    if unexplained(notice, "") != []:
        print("FAIL notice kinds should not fail the check")
        ok = False
    print("self-test: PASS" if ok else "self-test: FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
