"""Check developer and operation guide links, navigation and the CI test index offline."""
from pathlib import Path
import re
import sys
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
LINK = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")


def anchors(path):
    """The guide uses simple, unique ATX headings for fragment links."""
    for line in path.read_text(encoding="utf-8").splitlines():
        if match := re.match(r"^#{1,6}\s+(.+)$", line):
            yield re.sub(r"[^\w -]", "", match[1].strip().lower()).replace(" ", "-")


def check(root):
    entry = root / "AGENTS.md"
    guide = root / "docs/dev"
    index = guide / "MAP.md"
    pages = {entry, index, *guide.rglob("*.md")}
    skills = set((root / ".agents/skills").glob("*/SKILL.md"))
    links = {page: set() for page in pages | skills}
    errors = []

    for page in sorted(links):
        name = page.relative_to(root)
        if not page.is_file():
            errors.append(f"Missing guide: {name}")
            continue
        fenced = False
        for number, line in enumerate(page.read_text(encoding="utf-8").splitlines(), 1):
            if line.lstrip().startswith("```"):
                fenced = not fenced
                continue
            if fenced:
                continue
            for href in LINK.findall(line):
                url = urlsplit(href)
                if url.scheme or url.netloc:
                    continue
                path = (page.parent / unquote(url.path)).resolve() if url.path else page
                if root not in path.parents or not path.is_file():
                    errors.append(f"{name}:{number}: missing local file: {href}")
                    continue
                links[page].add(path)
                if url.fragment and unquote(url.fragment) not in anchors(path):
                    errors.append(f"{name}:{number}: missing heading: {href}")

    pending = [entry]
    visited = set()
    while pending:
        page = pending.pop()
        if page not in visited:
            visited.add(page)
            pending.extend(links[page] & pages)
    for page in sorted(pages - visited):
        errors.append(f"No link from AGENTS.md to {page.relative_to(root)}")

    workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    for script in sorted(set(re.findall(r"\btests/[\w-]+\.py\b", workflow))):
        if (root / script) not in links[index]:
            errors.append(f"Add a link for {script} to docs/dev/MAP.md")
    return errors


if __name__ == "__main__":
    problems = check(ROOT)
    if problems:
        print("\n".join(problems), file=sys.stderr)
        sys.exit(1)
    print("PASS: developer and skill guide links, navigation and CI test index")
