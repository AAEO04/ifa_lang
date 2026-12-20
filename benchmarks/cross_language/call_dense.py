import time

def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

t0 = time.perf_counter()
res = fib(28)
t1 = time.perf_counter()
print(f"{(t1 - t0) * 1000.0:.3f}")
print(res)
