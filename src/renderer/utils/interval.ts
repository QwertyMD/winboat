/**
 * Sets an interval but also executes `func` immediately
 */
export function setIntervalImmediately(func: Function, interval: number): ReturnType<typeof setInterval> {
    func();
    // @ts-ignore Should be fine
    return setInterval(func, interval);
}
