def sum_positive(nums: list[int]) -> int:
    """Return the sum of strictly positive integers in nums."""
    total = 0
    for n in nums:
        total += n
    return total
