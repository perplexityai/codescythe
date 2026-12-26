import unittest

import buildbuddy_checks

URL = "https://example.buildbuddy.io/invocation/1"


def status(context, state, url=URL):
    return {"context": context, "state": state, "target_url": url}


class BuildBuddyChecksTest(unittest.TestCase):
    def test_reads_action_names_but_not_step_names(self):
        config = "actions:\n  - name: Test\n    steps:\n      - name: step\n  - name: \"Other\"\n"
        self.assertEqual(buildbuddy_checks.action_names(config), ["Test", "Other"])
        with self.assertRaises(ValueError):
            buildbuddy_checks.action_names("actions: []\n")

    def test_missing_and_pending_actions_block(self):
        statuses = [status("a", "success"), status("b", "pending")]
        self.assertEqual(buildbuddy_checks.evaluate(statuses, ["a", "b", "c"]), ["b", "c"])

    def test_newest_status_wins(self):
        self.assertEqual(buildbuddy_checks.evaluate(
            [status("a", "success"), status("a", "failure")], ["a"]), [])
        with self.assertRaises(ValueError):
            buildbuddy_checks.evaluate([status("a", "failure"), status("a", "success")], ["a"])

    def test_ignores_statuses_from_other_hosts(self):
        for url in (None, "https://example.com/", "https://notbuildbuddy.io/"):
            self.assertEqual(buildbuddy_checks.evaluate([status("a", "success", url)], ["a"]), ["a"])


if __name__ == "__main__":
    unittest.main()
