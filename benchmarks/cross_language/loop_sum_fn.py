import time

def run_loop():
    i = 0
    acc = 0
    while i < 5000000:
        acc = acc + (i % 7)
        i = i + 1
    return acc

t0 = time.perf_counter()
res = run_loop()
t1 = time.perf_counter()
print(f"{(t1 - t0) * 1000.0:.3f}")
print(res)
