"""Run with: uv run --offline --no-project scripts/test_cv_compare.py"""

import csv
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("cv-compare.py")
SAMPLES = [(1024762, 1), (1055504, 1), (1087169, 4)]
OP = "lookup_hit"
DESIGN = "Tomb"


class CvCompareTest(unittest.TestCase):
    def compare(self, baseline, experiment=None, *args):
        with tempfile.TemporaryDirectory() as directory:
            paths = []
            for name, rows in [("baseline", baseline), ("experiment", experiment)]:
                if rows is None:
                    continue
                path = Path(directory) / f"{name}.csv"
                with path.open("w", newline="") as f:
                    writer = csv.writer(f)
                    writer.writerow(["operation", "design", "n", "ns_per_op"])
                    writer.writerows(rows)
                paths.append(path)
            return subprocess.run(
                [sys.executable, SCRIPT, *paths, *args],
                capture_output=True,
                text=True,
                check=False,
            )

    def tomb_rows(self, samples):
        return [(OP, DESIGN, n, ns) for n, ns in samples]

    def delta(self, report):
        return report.stdout.partition("\n  DELTA")[2]

    def test_mismatched_grids(self):
        for name, baseline, experiment in [
            ("truncated", SAMPLES, SAMPLES[:2]),
            ("equal count with duplicate", SAMPLES, SAMPLES[:2] + [SAMPLES[1]]),
            ("different multiplicity", SAMPLES + [SAMPLES[0]], SAMPLES + [SAMPLES[1]]),
            ("single sample", SAMPLES, SAMPLES[:1]),
        ]:
            with self.subTest(name=name):
                report = self.compare(self.tomb_rows(baseline), self.tomb_rows(experiment))
                self.assertNotEqual(report.returncode, 0, report.stdout)
                self.assertIn(f"{OP}/{DESIGN}", report.stderr)
                self.assertIn("sampled sizes", report.stderr)
                self.assertNotIn(DESIGN, self.delta(report))

    def test_matching_grids(self):
        repeated = SAMPLES + [SAMPLES[0]]
        for name, baseline, experiment, expected in [
            ("reordered", repeated, repeated[::-1], "+0.0%"),
            ("doubled", SAMPLES, [(n, 2 * ns) for n, ns in SAMPLES], "+100.0%"),
            ("outside band", SAMPLES + [(999999, 500)], SAMPLES + [(1087170, 500)], "+0.0%"),
        ]:
            with self.subTest(name=name):
                report = self.compare(
                    self.tomb_rows(baseline), self.tomb_rows(experiment),
                    "--min-n", "1024762", "--max-n", "1087169",
                )
                self.assertEqual(report.returncode, 0, report.stderr)
                (row,) = (
                    line.split()
                    for line in self.delta(report).splitlines()
                    if line.startswith(f"  {DESIGN} ")
                )
                self.assertEqual(row[3], expected)
                self.assertEqual(row[-1], "+0.0pp")

    def test_invalid_pair_does_not_hide_other_designs(self):
        common = [(OP, "Shared", n, ns) for n, ns in SAMPLES]
        baseline_only = [(OP, "BaselineOnly", n, ns) for n, ns in SAMPLES]
        experiment_only = [(OP, "ExperimentOnly", n, ns) for n, ns in SAMPLES]
        report = self.compare(
            self.tomb_rows(SAMPLES[:1]) + common + baseline_only,
            self.tomb_rows(SAMPLES) + common + experiment_only,
        )
        delta = self.delta(report)
        self.assertNotEqual(report.returncode, 0, report.stdout)
        self.assertNotIn(DESIGN, delta)
        self.assertRegex(delta, r"Shared\s+2\.00\s+2\.00\s+\+0\.0%")
        self.assertIn("(only in baseline: BaselineOnly)", delta)
        self.assertIn("(only in experiment: ExperimentOnly)", delta)

    def test_one_input(self):
        report = self.compare(self.tomb_rows(SAMPLES))
        self.assertEqual(report.returncode, 0, report.stderr)
        self.assertRegex(report.stdout, r"Tomb\s+3\s+2\.00\s+70\.7%\s+4\.00x")
        self.assertNotIn("DELTA", report.stdout)


if __name__ == "__main__":
    unittest.main()
