# Purpose: stop a build script with a filter that nobody named or read. docs/BUILD_FILTERS.md of lime-core has the rule.
# Use: python tests/test_build_filters.py            run the test
#      python tests/test_build_filters.py --release  also stop if the document still has an open point (DECISION or RELEASE)
#      python tests/test_build_filters.py --accept [<file>=<reason>]...
#   --accept writes the present state into txt/build_filters.tsv. Use it after a person read the change.
#   A build script names each filter in a comment at the end of a line, for example: # FILTER M-01
#   The document covers only the language model database. The ID of such a filter starts with M (model) or R (related).
#   A new filter of these needs a name in the script and an entry in the document. --accept refuses such a name without an entry.
#   The test prints the marks of all other scripts, which the document does not cover, so that none is forgotten.
#   If a file changed and has no new name, --accept also needs a reason, for example: scripts/build_x.py="only the output text changed"
#   The test looks at each .py file under scripts/, also in subfolders, and at each data file that a build script names.
#   A script that makes no supplied data has the mark "-" in place of the SHA-256. Give the reason as "<file>=-<reason>".
#   The test cannot understand the code. It only makes sure that a person reads each change and writes down the result.
#   The scripts are in several repositories. If a repository has a mark M, each entry M needs a mark there. The same applies to R.
#   The test also checks the document, which is in English only: the listed entries, the headings, the row counts, and the links.
#   The same file is in DIME, as scripts/test_build_filters.py. There, it reads the document from the submodule src/rust, or from the folder in LIME_CORE.
import hashlib
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST = ROOT / 'txt' / 'build_filters.tsv'
PLACE = '# Place: '
HEAD = 'file\tSHA-256\tfilters\treason'
NO_DATA = '-'
MARK = re.compile(r'# FILTER ((?:[A-Z]-\d\d)(?:, [A-Z]-\d\d)*)$', re.M)
ENTRY = re.compile(r'^#### ([A-Z]-\d\d) ', re.M)
DATA_FILE = re.compile(r'''['"/]([\w.-]+\.(?:bin|cin|csv|json|occ|sql|tsv|txt))\b''', re.I)
# The public list is the list of the first release. A new or a dropped entry needs a change here.
LISTED = 'M-02 M-03 M-05 M-07 M-08 M-09 M-10 M-11 M-12 M-13 M-14 M-15 R-02 R-03'.split()
# A filter of the language model database has one of these first letters.
MODEL_MARKS = ('M-', 'R-')
# The document has these headings in this order.
HEADINGS = ('## Rules', '## Summary', '## The language model', '## Suggestions for the next word', '## Other build steps')
# The list states only what the build does. It does not speak of an earlier state, of a filter to remove,
# or of the runtime code.
PAST = (r'(?i)not necessary|is removed|removed (?:filters|rules)|(?:are|were) removed|no longer|\bearlier\b(?! edition)|'
        r'\bhistorical\b|fourth model|字集查詢範圍|lime_ld_open_table|password|while you type|still type these words|'
        r'engine of|engine test|basescore|input table|快拼|移除|不必要|以前|。')
# A reader sees no product name. A link address and a comment are not visible.
PRODUCT = r'DIME|LIME|\bDime\b|\bLime\b'
HIDDEN = r'(?s)<!--.*?-->|(?<=\])\([^)\s]+\)'
# The scope, the first rule, and the rule that each entry must meet.
SCOPE = ('# Filters in the build of the language model database\n\n'
         'This document describes only how we build the language model database of lime-core at development time. '
         'It does not describe the runtime code of lime-core.\n')
NEED = ('1. The build uses only the filters in this list.\n', '2. Each filter has a clear need.\n',
        '3. A filter that is not in this list does not go into a release.\n')
# The rows of the model and of `related`.
COUNTS = ('188,812', '156,525', '111,274', '147,270', '603,881', '93,396')
CORES = (os.environ.get('LIME_CORE'), ROOT, ROOT / 'src' / 'rust')
DOCUMENT = next((path for core in CORES if core for path in [Path(core, 'docs', 'BUILD_FILTERS.md')] if path.exists()), None)


def text(path):
    return path.read_text('utf-8-sig').replace('\r\n', '\n')


def digest(path):
    """The SHA-256 does not depend on the line ends of the working copy or on a byte order mark."""
    return hashlib.sha256(path.read_bytes().removeprefix(b'\xef\xbb\xbf').replace(b'\r\n', b'\n')).hexdigest()


def tracked():
    """The repository files, including files in a Git archive."""
    output = subprocess.run(['git', '-C', str(ROOT), 'ls-files', '-z', '-c', '-o', '--exclude-standard'], check=False, capture_output=True)
    if output.returncode == 0:
        names = {name for name in output.stdout.decode().split('\0') if name}
    else:
        names = {path.relative_to(ROOT).as_posix() for path in ROOT.rglob('*') if path.is_file() and '.git' not in path.parts}
    return {name for name in names if (ROOT / name).is_file()}


def scripts(files):
    return {name for name in files if name.startswith('scripts/') and name.endswith('.py') and Path(name).name != Path(__file__).name}


def imports(name):
    """The other scripts that a script imports from its folder."""
    words = {word for line in re.findall(r'^\s*(?:from|import) +([\w, ]+)', text(ROOT / name), re.M) for word in re.findall(r'\w+', line)}
    return {f'{Path(name).parent.as_posix()}/{word}.py' for word in words if (ROOT / name).with_name(f'{word}.py').exists()}


def data_files(name, files):
    """The files of the repository with a name that occurs in the script. An output of the script is also in the result."""
    names = {found.lower() for found in DATA_FILE.findall(text(ROOT / name))}
    return {file for file in files if Path(file).name.lower() in names and ROOT / file != LIST}


def marks(name):
    return ', '.join(sorted({mark for line in MARK.findall(text(ROOT / name)) for mark in line.split(', ')})) if name.endswith('.py') else ''


def read_list():
    place, head, *lines = text(LIST).splitlines()
    if head != HEAD or not place.startswith(PLACE):
        raise ValueError(f'{LIST.name} has other columns')
    return {name: tuple(rest) for name, *rest in (line.split('\t') for line in lines)}


def builders(known):
    return {name for name, (value, _, _) in known.items() if name.endswith('.py') and value not in ('', NO_DATA)}


def missing(known, files):
    """The files that need a line in the list."""
    needed = scripts(files)
    for name in builders(known) & files:
        needed |= imports(name) | data_files(name, files)
    return needed - known.keys()


def slug(title):
    """The anchor that GitHub makes for a heading. Letters of each language stay."""
    return re.sub(r'[^\w\- ]', '', title.strip().lower()).replace(' ', '-')


def documented():
    return set(ENTRY.findall(text(DOCUMENT)))


def covered(found):
    """Split the marks of {file: marks} into those of the language model database and those of other data."""
    model, other = set(), {}
    for name, filters in sorted(found.items()):
        for mark in filter(None, filters.split(', ')):
            if mark.startswith(MODEL_MARKS):
                model.add(mark)
            else:
                other.setdefault(name, []).append(mark)
    return model, other


def show(other):
    for name, filters in other.items():
        print(f'not in the list of the language model database: {name}: {", ".join(filters)}', file=sys.stderr)


def accept(words):
    reasons = dict(word.replace('\\', '/').split('=', 1) for word in words)
    known, files, problems = read_list(), tracked(), []
    lines = {name: line for name, line in known.items() if name in files}
    waiting = missing(lines, files) | set(lines) | reasons.keys() & files
    while waiting:
        name = waiting.pop()
        value, old, reason = lines.get(name, ('', '', ''))
        given = reasons.pop(name, None)
        if given is not None and given.startswith('-'):
            if marks(name):
                problems.append(f'{name}: a script with a filter needs its SHA-256')
            lines[name] = NO_DATA, '', given[1:]
        elif value != NO_DATA or given:
            new = marks(name)
            changed = digest(ROOT / name) != value
            if changed and not given and not set(new.split(', ')) - set(old.split(', ')) - {''}:
                problems.append(f'{name}: the file is new or changed, and it has no new name of a filter. Give a reason.')
            lines[name] = digest(ROOT / name), new, given or reason
        if not lines[name][1] and not lines[name][2]:
            problems.append(f'{name}: no filter and no reason')
        waiting |= missing(lines, files)
        lines.update({name: ('', '', '') for name in waiting if name not in lines})
    names, other = covered({name: filters for name, (_, filters, _) in lines.items()})
    show(other)
    if not DOCUMENT:
        problems.append('the document is not here. Give the folder of lime-core in LIME_CORE.')
    elif names - documented():
        problems.append(f'the document does not have these filters: {sorted(names - documented())}')
    problems += [f'{name}: this file is not in the list' for name in reasons]
    if problems:
        raise SystemExit('\n'.join(sorted(set(problems))))
    content = [text(LIST).splitlines()[0], HEAD, *('\t'.join((name, *lines[name])) for name in sorted(lines))]
    LIST.write_text('\n'.join(content) + '\n', 'utf-8-sig', newline='\n')
    print(f'{LIST.relative_to(ROOT).as_posix()}: {len(lines)} files')


class BuildFilters(unittest.TestCase):
    def test_a_person_read_each_file(self):
        known, files = read_list(), tracked()
        self.assertEqual(sorted(missing(known, files)), [], 'new files: read them and use --accept')
        self.assertEqual(sorted(known.keys() - files), [], 'these files are missing')
        self.assertEqual([name for name, (value, _, _) in known.items() if value != NO_DATA and digest(ROOT / name) != value], [],
                         'these files changed: read the change, look for a filter, and use --accept')
        self.assertEqual({name: marks(name) for name in known}, {name: filters for name, (_, filters, _) in known.items()})
        self.assertEqual([name for name, (_, filters, reason) in known.items() if not filters and not reason], [], 'these files have no filter and no reason')

    def test_a_build_script_uses_only_build_scripts(self):
        known = read_list()
        wrong = {(name, other) for name in builders(known) for other in imports(name) if known.get(other, (NO_DATA,))[0] == NO_DATA}
        self.assertEqual(wrong, set())

    def test_each_mark_has_the_right_form(self):
        wrong = [f'{name}: {line.strip()}' for name in sorted(scripts(tracked())) for line in text(ROOT / name).splitlines()
                 if 'FILTER ' in line and not MARK.search(line)]
        self.assertEqual(wrong, [])

    @unittest.skipUnless(DOCUMENT, 'the document of lime-core is not here. Give the folder of lime-core in LIME_CORE.')
    def test_the_document_has_each_filter(self):
        entries = ENTRY.findall(text(DOCUMENT))
        self.assertEqual(len(entries), len(set(entries)), 'an entry occurs two times')
        used, other = covered({name: marks(name) for name in scripts(tracked())})
        show(other)
        self.assertEqual(sorted(used - set(entries)), [], 'the document does not have these filters')
        # The scripts are in several repositories. A repository without a mark of a letter has no script for those entries.
        here = {name for name in entries if name[:2] in {mark[:2] for mark in used}}
        self.assertEqual(sorted(here - used), [], 'no script has the comment FILTER for these entries')

    @unittest.skipUnless(DOCUMENT, 'the document of lime-core is not here. Give the folder of lime-core in LIME_CORE.')
    def test_there_is_only_the_english_list(self):
        self.assertEqual(sorted(path.name for path in DOCUMENT.parent.glob('BUILD_FILTERS*.md')), [DOCUMENT.name])

    @unittest.skipUnless(DOCUMENT, 'the document of lime-core is not here. Give the folder of lime-core in LIME_CORE.')
    def test_the_document_is_the_list_of_the_first_release(self):
        content = text(DOCUMENT)
        self.assertEqual(re.findall(r'^## .+$', content, re.M), list(HEADINGS))
        self.assertEqual(sorted(ENTRY.findall(content)), sorted(LISTED))
        summary = content.partition('\n## Summary\n')[2].partition('\n## ')[0]
        self.assertEqual(re.findall(r'^\| \[([MR]-\d\d)\]\(#([^)]+)\)', summary, re.M),
                         [(name, anchor) for name, anchor in ((title[:4], slug(title)) for title in re.findall(r'^#### (.+)$', content, re.M))],
                         'the summary table needs one row and the right link for each entry')
        self.assertEqual(sorted(set(re.findall(r'(?<![A-Za-z0-9])[A-Z]-\d\d(?!\d)', content)) - set(LISTED)), [], 'IDs without an entry')
        self.assertEqual(re.findall(r'<!--\s*(?:DECISION|RELEASE)', content), [])
        self.assertEqual(re.findall(PAST, content), [], 'the list speaks of a removed rule or of the runtime code')
        self.assertEqual(re.findall(PRODUCT, re.sub(HIDDEN, '', content)), [], 'a visible product name')
        self.assertTrue(content.lstrip('\ufeff').startswith(SCOPE), 'the document does not open with its scope')
        for need in NEED:
            self.assertIn(need, content)
        for count in COUNTS:
            self.assertRegex(content, rf'(?<![\d,.]){count}(?![\d]|[,.]\d)', count)

    @unittest.skipUnless(DOCUMENT, 'the document of lime-core is not here. Give the folder of lime-core in LIME_CORE.')
    def test_the_links_of_the_document_have_a_target(self):
        anchors = {slug(title) for title in re.findall(r'^#+ (.+)$', text(DOCUMENT), re.M)}
        for link in re.findall(r'\]\(([^)\s]+)\)', text(DOCUMENT)):
            if link.startswith('https://'):
                self.assertRegex(link, r'^https://github\.com/jrywu/(?:DIME|lime-core)/blob/[0-9a-f]{40}/', 'a link needs a commit')
                continue
            name, _, anchor = link.partition('#')
            if name:
                self.assertTrue((DOCUMENT.parent / name).is_file(), link)
            else:
                self.assertIn(anchor, anchors, link)

    @unittest.skipUnless('--release' in sys.argv, 'only for a release')
    def test_the_document_is_ready_for_a_release(self):
        self.assertTrue(DOCUMENT, 'the document is not here')
        self.assertEqual(re.findall(r'<!-- (?:DECISION|RELEASE).*?-->', text(DOCUMENT)), [])


if __name__ == '__main__':
    if '--accept' in sys.argv:
        accept([word for word in sys.argv[1:] if word != '--accept'])
    else:
        unittest.main(argv=[word for word in sys.argv if word != '--release'])
