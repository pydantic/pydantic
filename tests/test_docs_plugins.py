from __future__ import annotations

import sys
from pathlib import Path

import pytest

pytest.importorskip('mkdocs')
pytest.importorskip('pyupgrade')
pytest.importorskip('autoflake')

DOCS_PLUGINS_DIR = Path(__file__).parent.parent / 'docs/plugins'
if str(DOCS_PLUGINS_DIR) not in sys.path:
    sys.path.insert(0, str(DOCS_PLUGINS_DIR))

import main as docs_main  # noqa: E402


def test_upgrade_python_without_version_changes() -> None:
    md = '```python\nx: int = 1  # (1)!\n```\n\n1. Simple integer annotation.\n'
    assert docs_main.upgrade_python(md) == md


def test_upgrade_python_with_multiline_code_annotations() -> None:
    md = (
        '```python\n'
        'from typing_extensions import TypedDict\n'
        '\n'
        'class User(TypedDict):\n'
        '    name: str  # (1)!\n'
        '    age: int  # (2)!\n'
        '```\n'
        '\n'
        '1. First annotation paragraph.\n'
        '\n'
        '    Indented second paragraph for annotation 1.\n'
        '\n'
        '2. Second annotation item.\n'
    )
    expected = (
        '=== "Python 3.11 and above"\n'
        '\n'
        '    ```python\n'
        '    from typing_extensions import TypedDict\n'
        '\n'
        '    class User(TypedDict):\n'
        '        name: str  # (1)!\n'
        '        age: int  # (2)!\n'
        '    ```\n'
        '\n'
        '    1. First annotation paragraph.\n'
        '\n'
        '        Indented second paragraph for annotation 1.\n'
        '\n'
        '    2. Second annotation item.\n'
        '\n'
        '=== "Python 3.15 and above"\n'
        '\n'
        '    ```python\n'
        '    from typing import TypedDict\n'
        '\n'
        '    class User(TypedDict):\n'
        '        name: str  # (1)!\n'
        '        age: int  # (2)!\n'
        '    ```\n'
        '\n'
        '    1. First annotation paragraph.\n'
        '\n'
        '        Indented second paragraph for annotation 1.\n'
        '\n'
        '    2. Second annotation item.\n'
    )
    assert docs_main.upgrade_python(md) == expected


def test_upgrade_python_indented_block_with_annotations() -> None:
    md = (
        '!!! note\n'
        '    ```python\n'
        '    from typing_extensions import TypedDict\n'
        '\n'
        '    class Item(TypedDict):\n'
        '        id: int  # (1)!\n'
        '    ```\n'
        '\n'
        '    1. Indented code block annotation.\n'
    )
    expected = (
        '!!! note\n'
        '    === "Python 3.11 and above"\n'
        '\n'
        '        ```python\n'
        '        from typing_extensions import TypedDict\n'
        '\n'
        '        class Item(TypedDict):\n'
        '            id: int  # (1)!\n'
        '        ```\n'
        '\n'
        '        1. Indented code block annotation.\n'
        '\n'
        '    === "Python 3.15 and above"\n'
        '\n'
        '        ```python\n'
        '        from typing import TypedDict\n'
        '\n'
        '        class Item(TypedDict):\n'
        '            id: int  # (1)!\n'
        '        ```\n'
        '\n'
        '        1. Indented code block annotation.\n'
    )
    assert docs_main.upgrade_python(md) == expected


def test_upgrade_python_preserves_annotated_import() -> None:
    md = (
        '```python\n'
        'from typing_extensions import TypedDict  # (1)!\n'
        '\n'
        'class User(TypedDict):\n'
        '    name: str\n'
        '```\n'
        '\n'
        '1. Import explanation.\n'
    )
    result = docs_main.upgrade_python(md)
    assert 'from typing_extensions import TypedDict  # (1)!' in result
    assert 'from typing import TypedDict  # (1)!' in result


def test_upgrade_python_skip_flag() -> None:
    md = '```python {upgrade="skip"}\nfrom typing_extensions import TypedDict\n```\n'
    assert docs_main.upgrade_python(md) == md
