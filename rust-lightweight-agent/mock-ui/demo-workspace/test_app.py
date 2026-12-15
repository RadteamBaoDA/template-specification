import unittest
from app import sum_positive


class TestApp(unittest.TestCase):
    def test_sum_positive_mixed(self):
        self.assertEqual(sum_positive([1, -2, 3, 0, -5]), 4)

    def test_sum_positive_empty(self):
        self.assertEqual(sum_positive([]), 0)

    def test_sum_positive_all_negative(self):
        self.assertEqual(sum_positive([-1, -10]), 0)


if __name__ == "__main__":
    unittest.main()
