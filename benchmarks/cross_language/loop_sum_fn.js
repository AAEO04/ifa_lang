function run_loop() {
    let i = 0;
    let acc = 0;
    while (i < 5000000) {
        acc = acc + (i % 7);
        i = i + 1;
    }
    return acc;
}
const t0 = performance.now();
const res = run_loop();
const t1 = performance.now();
console.log((t1 - t0).toFixed(3));
console.log(res);
