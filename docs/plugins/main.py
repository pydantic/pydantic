from __future__ import annotations as _annotations

import json
import logging
import os
import re
import textwrap
import tomllib
from pathlib import Path
from textwrap import indent

import autoflake
import pyupgrade._main as pyupgrade_main  # type: ignore
import requests
import yaml
from build.__main__ import (
    build_package,
)  # Might be private, but there's currently no public API to programmatically build wheels..
from jinja2 import Template  # type: ignore
from mkdocs.config.defaults import MkDocsConfig
from mkdocs.exceptions import PluginError
from mkdocs.plugins import event_priority
from mkdocs.structure.files import Files
from mkdocs.structure.pages import Page
from packaging.version import Version

logger = logging.getLogger('mkdocs.plugin')
THIS_DIR = Path(__file__).parent
DOCS_DIR = THIS_DIR.parent
PROJECT_ROOT = DOCS_DIR.parent


try:
    from .conversion_table import conversion_table
except ImportError:
    # Due to how MkDocs requires this file to be specified (as a path and not a
    # dot-separated module name), relative imports don't work:
    # MkDocs is adding the dir. of this file to `sys.path` and uses
    # `importlib.spec_from_file_location` and `module_from_spec`, which isn't ideal.
    from conversion_table import conversion_table

# Start definition of MkDocs hooks


@event_priority(100)  # Run before the mkdocstrings plugin.
def on_config(config: MkDocsConfig) -> None:
    """
    Register the Griffe extension documenting the `ModelMetaclass` properties on `BaseModel`.

    This isn't done in `mkdocs.yml`, as its mkdocstrings options are also used by the unified documentation
    (see https://github.com/pydantic/unified-docs), which can't load extensions from this repository.
    """
    python_handler = config.plugins['mkdocstrings'].config.handlers['python']
    options = python_handler.setdefault('options', {})
    options.setdefault('extensions', []).append(str(THIS_DIR / 'griffe_model_metaclass.py'))


def on_pre_build(config: MkDocsConfig) -> None:
    """
    Before the build starts.
    """
    add_changelog()
    if not config.site_url:
        raise PluginError("'site_url' must be set")
    add_mkdocs_run_deps(config.site_url)


def on_page_markdown(markdown: str, page: Page, config: MkDocsConfig, files: Files) -> str:
    """
    Called on each file after it is read and before it is converted to HTML.
    """
    markdown = upgrade_python(markdown)
    markdown = insert_json_output(markdown)
    if md := render_index(markdown, page):
        return md
    if md := render_why(markdown, page):
        return md
    if md := render_pydantic_settings(markdown, page):
        return md
    elif md := build_schema_mappings(markdown, page):
        return md
    elif md := build_conversion_table(markdown, page):
        return md
    elif md := devtools_example(markdown, page):
        return md
    elif md := populate_pydantic_people(markdown, page):
        return md
    else:
        return markdown


# End definition of MkDocs hooks


def add_changelog() -> None:
    history = (PROJECT_ROOT / 'HISTORY.md').read_text(encoding='utf-8')
    history = re.sub(r'(\s)@([\w\-]+)', r'\1[@\2](https://github.com/\2)', history, flags=re.I)
    history = re.sub(r'\[GitHub release]\(', r'[:simple-github: GitHub release](', history)
    history = re.sub('@@', '@', history)
    new_file = DOCS_DIR / 'changelog.md'

    # avoid writing file unless the content has changed to avoid infinite build loop
    if not new_file.is_file() or new_file.read_text(encoding='utf-8') != history:
        new_file.write_text(history, encoding='utf-8')


def add_mkdocs_run_deps(site_url: str) -> None:
    # set the pydantic, pydantic-core, pydantic-extra-types versions to configure for running examples in the browser
    pyproject_toml = (PROJECT_ROOT / 'pyproject.toml').read_text()
    m = re.search(r'pydantic-core==(.+?)["\']', pyproject_toml)
    if not m:
        logger.info(
            "Could not find pydantic-core version in pyproject.toml, this is expected if you're using a git ref"
        )
        return

    pydantic_core_version = m.group(1)

    version_py = (PROJECT_ROOT / 'pydantic' / 'version.py').read_text()
    pydantic_version_str: str = re.search(r'^VERSION ?= (["\'])(.+)\1', version_py, flags=re.M).group(2)  # pyright: ignore[reportOptionalMemberAccess]
    if os.getenv('CI') and Version(pydantic_version_str).local == 'dev':
        build_package(
            PROJECT_ROOT,
            DOCS_DIR,
            distributions=['wheel'],
        )
        wheel_file = next(DOCS_DIR.glob('*.whl'))
        pydantic_dep = f'{site_url.removesuffix("/").removesuffix("/latest")}/dev/{wheel_file.name}'
    else:
        pydantic_dep = f'pydantic=={pydantic_version_str}'

    uv_lock = (PROJECT_ROOT / 'uv.lock').read_text()
    pydantic_extra_types_version: str = re.search(r'name = "pydantic-extra-types"\nversion = "(.+?)"', uv_lock).group(1)  # pyright: ignore[reportOptionalMemberAccess]

    mkdocs_run_deps = json.dumps(
        [
            pydantic_dep,
            'email-validator>=2.0.0',
            f'pydantic-core=={pydantic_core_version}',
            f'pydantic-extra-types=={pydantic_extra_types_version}',
        ]
    )
    logger.info('Setting mkdocs_run_deps=%s', mkdocs_run_deps)

    html = f"""\
    <script>
    window.mkdocs_run_deps = {mkdocs_run_deps}
    </script>
"""
    path = DOCS_DIR / 'theme/mkdocs_run_deps.html'
    path.write_text(html)


MIN_MINOR_VERSION = 11
MAX_MINOR_VERSION = 15


_ANNOTATION_COMMENT_RE = re.compile(r'#\s*\(\d+\)!')
_FENCE_OPEN_RE = re.compile(r'^(?P<indent>[ \t]*)(?P<fence>`{3,})(?P<info>[ \t]*py[^\n]*)\n?$')
_LIST_ITEM_RE = re.compile(r'^(?P<indent>[ \t]*)\d+\.[ \t]+')


def _extract_annotation_block(lines: list[str], start_idx: int, base_indent: str) -> tuple[str, int]:
    """
    Starting at `start_idx` (immediately after a closing code fence), extract any trailing
    whitespace followed by a Markdown ordered list of MkDocs code annotations (`1. ...`),
    including multi-line items, blank lines between items, and indented continuation blocks.
    Returns `(annotation_text, next_line_index)`.
    """
    n = len(lines)
    idx = start_idx

    while idx < n and lines[idx].strip() == '':
        idx += 1

    if idx >= n:
        return '', start_idx

    first_item = _LIST_ITEM_RE.match(lines[idx])
    if not first_item or len(first_item.group('indent')) < len(base_indent):
        return '', start_idx

    list_indent_len = len(first_item.group('indent'))
    last_content_idx = idx

    while idx < n:
        line = lines[idx]
        if line.strip() == '':
            idx += 1
            continue

        item_match = _LIST_ITEM_RE.match(line)
        line_indent_len = len(line) - len(line.lstrip(' \t'))

        if item_match and len(item_match.group('indent')) == list_indent_len:
            last_content_idx = idx
            idx += 1
        elif line_indent_len > list_indent_len:
            last_content_idx = idx
            idx += 1
        elif line_indent_len == list_indent_len and idx > 0 and lines[idx - 1].strip() != '':
            last_content_idx = idx
            idx += 1
        else:
            break

    end_idx = last_content_idx + 1
    while end_idx < n and lines[end_idx].strip() == '':
        end_idx += 1

    return ''.join(lines[start_idx:end_idx]), end_idx


def _upgrade_code_preserving_annotations(code: str, min_version: int) -> str:
    upgraded = pyupgrade_main._fix_plugins(
        code,
        settings=pyupgrade_main.Settings(
            min_version=(3, min_version),
            keep_percent_format=True,
            keep_mock=False,
            keep_runtime_typing=True,
        ),
    )
    if _ANNOTATION_COMMENT_RE.search(upgraded):
        lines = upgraded.splitlines(keepends=True)
        annotated_lines = {i: line for i, line in enumerate(lines) if _ANNOTATION_COMMENT_RE.search(line)}
        cleaned = _upgrade_code(code, min_version)
        if all(
            _ANNOTATION_COMMENT_RE.search(line).group(0) in cleaned  # type: ignore[union-attr]
            for line in annotated_lines.values()
        ):
            return cleaned
        return upgraded
    return _upgrade_code(code, min_version)


def upgrade_python(markdown: str) -> str:
    """
    Apply pyupgrade to all Python code blocks, unless explicitly skipped, create a tab for each version.
    """
    lines = markdown.splitlines(keepends=True)
    result: list[str] = []
    idx = 0
    n = len(lines)

    while idx < n:
        open_match = _FENCE_OPEN_RE.match(lines[idx])
        if not open_match:
            result.append(lines[idx])
            idx += 1
            continue

        base_indent = open_match.group('indent')
        fence = open_match.group('fence')
        info = open_match.group('info')
        prefix = f'{fence}{info}'
        close_fence_re = re.compile(rf'^{re.escape(base_indent)}{re.escape(fence)}[ \t]*\n?$')

        code_start = idx + 1
        close_idx = code_start
        while close_idx < n and not close_fence_re.match(lines[close_idx]):
            close_idx += 1

        if close_idx >= n:
            result.append(lines[idx])
            idx += 1
            continue

        closing_line = lines[close_idx]
        raw_code_lines = lines[code_start:close_idx]
        if base_indent:
            dedented_lines = [
                line[len(base_indent) :] if line.startswith(base_indent) else line for line in raw_code_lines
            ]
        else:
            dedented_lines = raw_code_lines
        py_code = ''.join(dedented_lines)

        annotations, next_idx = _extract_annotation_block(lines, close_idx + 1, base_indent)
        if annotations and base_indent:
            dedented_ann_lines = [
                line[len(base_indent) :] if line.startswith(base_indent) else line
                for line in annotations.splitlines(keepends=True)
            ]
            annotations_dedented = ''.join(dedented_ann_lines)
        else:
            annotations_dedented = annotations

        original_block = ''.join(lines[idx:next_idx])

        if 'upgrade="skip"' in prefix or not py_code.strip():
            result.append(original_block)
            idx = next_idx
            continue

        if m := re.search(r'requires="3.(\d+)"', prefix):
            min_minor_version = int(m.group(1))
        else:
            min_minor_version = MIN_MINOR_VERSION

        output: list[str] = []
        last_code = py_code
        for minor_version in range(min_minor_version, MAX_MINOR_VERSION + 1):
            if minor_version == min_minor_version:
                tab_code = py_code
            else:
                tab_code = _upgrade_code_preserving_annotations(py_code, minor_version)
                if tab_code == last_code:
                    continue
                last_code = tab_code

            if not tab_code.endswith('\n'):
                tab_code += '\n'

            closing_fence = closing_line.strip()
            block_text = f'{prefix}\n{tab_code}{closing_fence}\n{annotations_dedented}'.rstrip('\n')
            content = indent(block_text, ' ' * 4)
            tab_block = f'=== "Python 3.{minor_version} and above"\n\n{content}'
            if base_indent:
                tab_block = indent(tab_block, base_indent)
            output.append(tab_block)

        if len(output) <= 1:
            result.append(original_block)
        else:
            trailing_newlines = ''
            if original_block.endswith('\n\n'):
                trailing_newlines = '\n\n'
            elif original_block.endswith('\n'):
                trailing_newlines = '\n'
            result.append('\n\n'.join(output) + trailing_newlines)

        idx = next_idx

    return ''.join(result)


def _upgrade_code(code: str, min_version: int) -> str:
    upgraded = pyupgrade_main._fix_plugins(
        code,
        settings=pyupgrade_main.Settings(
            min_version=(3, min_version),
            keep_percent_format=True,
            keep_mock=False,
            keep_runtime_typing=True,
        ),
    )
    return autoflake.fix_code(upgraded, remove_all_unused_imports=True)


def insert_json_output(markdown: str) -> str:
    """
    Find `output="json"` code fence tags and replace with a separate JSON section
    """

    def replace_json(m: re.Match[str]) -> str:
        start, attrs, code = m.groups()

        def replace_last_print(m2: re.Match[str]) -> str:
            ind, json_text = m2.groups()
            json_text = indent(json.dumps(json.loads(json_text), indent=2), ind)
            # no trailing fence as that's not part of code
            return f'\n{ind}```\n\n{ind}JSON output:\n\n{ind}```json\n{json_text}\n'

        code = re.sub(r'\n( *)"""(.*?)\1"""\n$', replace_last_print, code, flags=re.S)
        return f'{start}{attrs}{code}{start}\n'

    return re.sub(r'(^ *```)([^\n]*?output="json"[^\n]*?\n)(.+?)\1', replace_json, markdown, flags=re.M | re.S)


def get_orgs_data() -> list[dict[str, str]]:
    with (THIS_DIR / 'orgs.toml').open('rb') as f:
        orgs_data = tomllib.load(f)
    return orgs_data['orgs']


tile_template = """
<div class="tile">
  <a href="why/#org-{key}" title="{name}">
    <img src="logos/{key}_logo.png" alt="{name}" />
  </a>
</div>"""


def render_index(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'index.md':
        return None

    if version := os.getenv('PYDANTIC_VERSION'):
        url = f'https://github.com/pydantic/pydantic/releases/tag/{version}'
        version_str = f'Documentation for version: [{version}]({url})'
    elif (version_ref := os.getenv('GITHUB_REF')) and version_ref.startswith('refs/tags/'):
        version = re.sub('^refs/tags/', '', version_ref.lower())
        url = f'https://github.com/pydantic/pydantic/releases/tag/{version}'
        version_str = f'Documentation for version: [{version}]({url})'
    elif sha := os.getenv('GITHUB_SHA'):
        url = f'https://github.com/pydantic/pydantic/commit/{sha}'
        sha = sha[:7]
        version_str = f'Documentation for development version: [{sha}]({url})'
    else:
        version_str = 'Documentation for development version'
    logger.info('Setting version prefix: %r', version_str)
    markdown = re.sub(r'{{ *version *}}', version_str, markdown)

    elements = [tile_template.format(**org) for org in get_orgs_data()]

    orgs_grid = f'<div id="grid-container"><div id="company-grid" class="grid">{"".join(elements)}</div></div>'
    return re.sub(r'{{ *organisations *}}', orgs_grid, markdown)


def render_why(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'why.md':
        return None

    with (THIS_DIR / 'using.toml').open('rb') as f:
        using = tomllib.load(f)['libs']

    libraries = '\n'.join('* [`{repo}`](https://github.com/{repo}) {stars:,} stars'.format(**lib) for lib in using)
    markdown = re.sub(r'{{ *libraries *}}', libraries, markdown)
    default_description = '_(Based on the criteria described above)_'

    elements = [
        f'### {org["name"]} {{#org-{org["key"]}}}\n\n{org.get("description") or default_description}'
        for org in get_orgs_data()
    ]
    return re.sub(r'{{ *organisations *}}', '\n\n'.join(elements), markdown)


def render_pydantic_settings(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'concepts/pydantic_settings.md':
        return None

    req = requests.get('https://raw.githubusercontent.com/pydantic/pydantic-settings/main/docs/index.md')
    if req.status_code != 200:
        logger.warning(
            'Got HTTP status %d when trying to fetch content of the `pydantic-settings` docs', req.status_code
        )
        return

    docs_content = req.text.strip()

    return re.sub(r'{{ *pydantic_settings *}}', docs_content, markdown)


def _generate_table_row(col_values: list[str]) -> str:
    return f'| {" | ".join(col_values)} |\n'


def _generate_table_heading(col_names: list[str]) -> str:
    return _generate_table_row(col_names) + _generate_table_row(['-'] * len(col_names))


def build_schema_mappings(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'concepts/json_schema.md':
        return None

    col_names = [
        'Python type',
        'JSON Schema Type',
        'Additional JSON Schema',
        'Defined in',
        'Notes',
    ]
    table_text = _generate_table_heading(col_names)

    with (THIS_DIR / 'schema_mappings.toml').open('rb') as f:
        table = tomllib.load(f)

    for t in table.values():
        py_type = t['py_type']
        json_type = t['json_type']
        additional = t['additional']
        defined_in = t['defined_in']
        notes = t['notes']
        if additional and not isinstance(additional, str):
            additional = json.dumps(additional)
        cols = [f'`{py_type}`', f'`{json_type}`', f'`{additional}`' if additional else '', defined_in, notes]
        table_text += _generate_table_row(cols)

    return re.sub(r'{{ *schema_mappings_table *}}', table_text, markdown)


def build_conversion_table(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'concepts/conversion_table.md':
        return None

    filtered_table_predicates = {
        'all': lambda r: True,
        'json': lambda r: r.json_input,
        'json_strict': lambda r: r.json_input and r.strict,
        'python': lambda r: r.python_input,
        'python_strict': lambda r: r.python_input and r.strict,
    }

    for table_id, predicate in filtered_table_predicates.items():
        table_markdown = conversion_table.filtered(predicate).as_markdown()
        table_markdown = textwrap.indent(table_markdown, '    ')
        markdown = re.sub(rf'{{{{ *conversion_table_{table_id} *}}}}', table_markdown, markdown)

    return markdown


def devtools_example(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'integrations/devtools.md':
        return None

    html = (THIS_DIR / 'devtools_output.html').read_text().strip('\n')
    full_html = f'<div class="highlight">\n<pre><code>{html}</code></pre>\n</div>'
    return re.sub(r'{{ *devtools_example *}}', full_html, markdown)


experts_template = Template(
    """
<div class="user-list user-list-center">
    {% for user in people.experts %}
    <div class="user">
        <a href="{{ user.url }}" target="_blank">
            <div class="avatar-wrapper">
                <img src="{{ user.avatarUrl }}"/>
            </div>
            <div class="title">@{{ user.login }}</div>
        </a>
        <div class="count">Questions replied: {{ user.count }}</div>
    </div>
    {% endfor %}
</div>
"""
)

most_active_users_template = Template(
    """

<div class="user-list user-list-center">
    {% for user in people.last_month_active %}
    <div class="user">
        <a href="{{ user.url }}" target="_blank">
            <div class="avatar-wrapper">
                <img src="{{ user.avatarUrl }}"/>
            </div>
            <div class="title">@{{ user.login }}</div>
        </a>
        <div class="count">Questions replied: {{ user.count }}</div>
    </div>
    {% endfor %}
</div>
"""
)

top_contributors_template = Template(
    """
<div class="user-list user-list-center">
    {% for user in people.top_contributors %}
    <div class="user">
        <a href="{{ user.url }}" target="_blank">
            <div class="avatar-wrapper">
                <img src="{{ user.avatarUrl }}"/>
            </div>
            <div class="title">@{{ user.login }}</div>
        </a>
        <div class="count">Contributions: {{ user.count }}</div>
    </div>
    {% endfor %}
</div>
"""
)

top_reviewers_template = Template(
    """
<div class="user-list user-list-center">
    {% for user in people.top_reviewers %}
    <div class="user">
        <a href="{{ user.url }}" target="_blank">
            <div class="avatar-wrapper">
                <img src="{{ user.avatarUrl }}"/>
            </div>
            <div class="title">@{{ user.login }}</div>
        </a>
        <div class="count">Reviews: {{ user.count }}</div>
    </div>
    {% endfor %}
</div>
"""
)

maintainers_template = Template(
    """
<div class="user-list user-list-center">
    {% for user in people.maintainers %}
    <div class="user">
        <a href="{{ user.url }}" target="_blank">
            <div class="avatar-wrapper">
                <img src="{{ user.avatarUrl }}"/>
            </div>
            <div class="title">@{{ user.login }}</div>
        </a>
    </div>
    {% endfor %}
</div>
"""
)


def populate_pydantic_people(markdown: str, page: Page) -> str | None:
    if page.file.src_uri != 'pydantic_people.md':
        return None

    # read people.yml file data
    with (THIS_DIR / 'people.yml').open('rb') as f:
        people = yaml.load(f, Loader=yaml.FullLoader)

    # Render the templates
    for name, template in [
        ('experts', experts_template),
        ('most_active_users', most_active_users_template),
        ('top_contributors', top_contributors_template),
        ('top_reviewers', top_reviewers_template),
        ('maintainers', maintainers_template),
    ]:
        rendered = template.render(people=people)
        markdown = re.sub(f'{{{{ {name} }}}}', rendered, markdown)

    return markdown
