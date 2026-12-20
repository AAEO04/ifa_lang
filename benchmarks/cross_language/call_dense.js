function fib(n) {
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}

const t0 = performance.now();
const res = fib(28);
const t1 = performance.now();
console.log((t1 - t0).toFixed(3));
console.log(res);
