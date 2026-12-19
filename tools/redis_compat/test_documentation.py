"""Only descriptive wording may vary in command discovery replies."""
import unittest

from server_cases import command_docs, help_shape


def bulk(text):
    return ["$", text.encode().hex()]


class DocumentationTests(unittest.TestCase):
    def test_help(self):
        def shape(usage="GET <pattern>", text="Read a setting.", tag="+"):
            return help_shape(["CONFIG", "HELP"], ["*", [
                ["+", "CONFIG <subcommand>. Options"], ["+", usage], bulk("    " + text) if tag == "$" else [tag, "    " + text],
            ]])

        self.assertEqual(shape(), shape(text="List matching settings."))
        self.assertNotEqual(shape(), shape(usage="GET"))
        self.assertNotEqual(shape(), shape(tag="$"))
        with self.assertRaises(ValueError):
            shape(text="")

    def test_history_and_arguments(self):
        def docs(version="1.0", text="Read a value.", name="key"):
            return command_docs(["%", [[bulk("get"), ["%", [
                [bulk("summary"), bulk(text)],
                [bulk("history"), ["*", [["*", [bulk(version), bulk(text)]]]]],
                [bulk("arguments"), ["*", [["%", [[bulk("name"), bulk(name)]]]]]],
            ]]]]])

        self.assertEqual(docs(), docs(text="Look up a value."))
        self.assertNotEqual(docs(), docs(version="2.0"))
        self.assertNotEqual(docs(), docs(name="other"))

    def test_search_value(self):
        def shape(text, value):
            return help_shape(["FT.CONFIG", "HELP"], ["*", [["*", [
                ["+", "TIMEOUT"], ["+", "Description"], ["+", text], ["+", "Value"], bulk(value),
            ]]]])

        self.assertEqual(shape("Deadline", "10"), shape("Timeout", "10"))
        self.assertNotEqual(shape("Deadline", "10"), shape("Deadline", "20"))


if __name__ == "__main__":
    unittest.main()
