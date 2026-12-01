import tempfile
import unittest
from pathlib import Path

from generate_docs import item_doc


class RustdocExportTests(unittest.TestCase):
    def test_export_reads_structured_russian_docs(self):
        page = """<main><section id="main-content">
<div class="main-heading"><a class="src" href="../src/nyagram/lib.rs.html#5">Source</a></div>
<pre class="rust item-decl"><code>pub fn sample&lt;T&gt;(pair: (u8, u8)) -&gt; Result&lt;u8&gt;<div class="where">where
    T: Send,</div></code></pre>
<span class="item-info"><div class="stab deprecated"><span class="emoji">👎</span>
<span>Deprecated since 0.2.0: Используйте новую функцию.</span></div></span>
<details class="top-doc"><div class="docblock">
<p>Возвращает первый элемент пары.</p>
<h2><a class="doc-anchor" href="#params">§</a>Параметры</h2>
<ul><li><code>pair</code> — пара чисел.</li></ul>
<h2><a class="doc-anchor" href="#returns">§</a>Возвращаемое значение</h2>
<p>Первое число пары.</p>
<h2><a class="doc-anchor" href="#errors">§</a>Errors</h2>
<p>Ошибка при переполнении.</p>
<h2><a class="doc-anchor" href="#since">§</a>Доступность</h2>
<p>Начиная с версии Nyagram 0.1.0.</p>
<h2><a class="doc-anchor" href="#example">§</a>Примеры</h2>
<pre><code>sample((1, 2));</code></pre>
</div></details></section></main>"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "fn.sample.html"
            path.write_text(page, encoding="utf-8")
            entry = item_doc(path, "fn", "sample")

        method = entry["methods"][0]
        self.assertEqual(entry["description"], "Возвращает первый элемент пары.")
        self.assertEqual(entry["since"], "0.1.0")
        self.assertEqual(method["since"], "0.1.0")
        self.assertEqual(method["deprecation"], {
            "isDeprecated": True, "since": "0.2.0", "description": "Используйте новую функцию.",
        })
        self.assertEqual(method["parameters"], [
            {"name": "pair", "type": "(u8, u8)", "desc": "пара чисел."},
        ])
        self.assertEqual(method["returns"], {"type": "Result<u8>", "desc": "Первое число пары."})
        self.assertEqual(method["exceptions"][0]["desc"], "Ошибка при переполнении.")
        self.assertIn("sample((1, 2));", method["example"])


if __name__ == "__main__":
    unittest.main()
