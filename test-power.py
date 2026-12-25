import csv
import importlib.util
import io
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('power', Path(__file__).with_name('power-check.py'))
power = importlib.util.module_from_spec(spec)
spec.loader.exec_module(power)


class PowerCheck(unittest.TestCase):
    def test_energy_units(self):
        buffer = io.StringIO()
        with patch.object(power.time, 'monotonic', side_effect=[0, 0, 0, 5, 5, 10, 10]), \
             patch.object(power.time, 'sleep'), patch('builtins.print') as result, \
             patch.object(power, 'battery_sample', side_effect=[(7200000, n) for n in (100000, 90000, 80000)]):
            power.measure(None, None, 10, 5, buffer)
        self.assertEqual(result.call_args.args[0].count('7.200'), 2)
        self.assertEqual(len(list(csv.reader(buffer.getvalue().splitlines()))), 4)

    def test_charging_invalidates_sample(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / 'status').write_text('Charging')
            with self.assertRaises(RuntimeError):
                power.battery_sample(Path(folder))

    def test_process_counters_and_reuse(self):
        pid = os.getpid()
        born = power.stat(pid)[1]
        stats, pss, missed = power.process_sample(pid, born)
        self.assertGreater(pss, 0)
        self.assertEqual(missed, 0)
        self.assertIn((pid, born, "cpu"), stats)
        self.assertEqual(power.delta({(1, 7, "cpu"): 3}, {(1, 6, "cpu"): 1}, "cpu"), 0)
        self.assertEqual(power.delta({(1, 6, "cpu"): 3}, {(1, 6, "cpu"): 1}, "cpu"), 2)
        with self.assertRaises(RuntimeError):
            power.process_sample(pid, born + 1)


if __name__ == '__main__':
    unittest.main()
