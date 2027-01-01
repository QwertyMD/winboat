// Coordinates are pixels on the little 320 × 200 display. Draw the landscape once,
// then composite the moving sprites over that bitmap, independent of window size.
const width = 320;
const height = 200;
const horizon = 119;

function surface() {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    return canvas.getContext("2d")!;
}

function brushes(ctx: CanvasRenderingContext2D) {
    const rect = (color: string, x: number, y: number, w = 1, h = 1) => {
        ctx.fillStyle = color;
        ctx.fillRect(Math.round(x), Math.round(y), Math.round(w), Math.round(h));
    };
    function oval(color: string, x: number, y: number, rx: number, ry = rx) {
        for (let i = -ry; i <= ry; i++) {
            const dx = Math.round(rx * Math.sqrt(1 - (i / ry) ** 2));
            rect(color, x - dx, y + i, dx * 2 + 1);
        }
    }
    return { rect, oval };
}

function landscape(night: boolean) {
    const ctx = surface();
    const { rect, oval } = brushes(ctx);
    let seed = 5379;
    const rand = (n: number) => {
        seed = (seed * 16807) % 2147483647;
        return Math.floor((seed / 2147483647) * n);
    };
    const sky = ctx.createLinearGradient(0, 0, 0, horizon);
    const colors = night
        ? ["#0b142e", "#1a2857", "#394987", "#6961a0", "#fd997e"]
        : ["#164678", "#4689ac", "#f49779", "#ffc279", "#ffe9a3"];
    colors.forEach((c, i) => sky.addColorStop(i / 4, c));
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, width, horizon);
    const light = night ? "#fffce2" : "#fff7bd";
    const shadow = night ? "#0b142f" : "#142942";
    for (let i = 0; i < (night ? 125 : 20); i++) rect("#ffffff96", rand(width), rand(66));
    oval(night ? "#8ac6ff22" : "#ffd78340", 210, 65, 37);
    oval(night ? "#bae8ff35" : "#ffe28f65", 210, 65, 32);
    oval(light, 210, 65, 27);
    if (night) {
        for (let i = 0; i < 12; i++) oval("#dbd8be", 195 + rand(25), 51 + rand(29), 1 + rand(3));
    }

    // Sunlit cloud banks, with broken, stepped undersides.
    function cloud(x: number, y: number, size: number) {
        const top = night ? "#6376ae" : "#ffdbac";
        const mid = night ? "#364780" : "#ff9a70";
        const low = night ? "#242e60" : "#be6876";
        for (let i = 0; i < 14; i++) {
            const offset = rand(size * 4) - size * 2;
            const r = Math.max(3, Math.floor((size - Math.abs(offset) * 0.36) * (0.55 + rand(50) / 100)));
            oval(top, x + offset, y - r / 2, r + 4, r);
            oval(mid, x + offset - 2, y - r / 2 + 2, r + 5, r);
        }
        for (let i = 0; i < 12; i++) oval(low, x + rand(size * 4) - size * 2, y - 1, rand(12) + 7, rand(7) + 2);
        for (let i = 0; i < 14; i++) rect(low, x + rand(size * 5) - size * 3, y + rand(13), rand(35) + 4, 1 + rand(2));
    }
    cloud(4, 43, 27);
    cloud(80, 59, 14);
    cloud(310, 49, 28);
    cloud(275, 62, 13);
    for (let i = 0; i < 27; i++) rect(night ? "#a49acd" : "#ffe1b1", rand(320), 65 + rand(22), 5 + rand(28));

    // Distant ridges and the port across the water.
    for (let layer = 0; layer < 3; layer++) {
        const tint = (night ? ["#56477b", "#333668", "#212950"] : ["#c56c71", "#875374", "#53496c"])[layer];
        for (let x = 0; x < width; x++) {
            const top = 93 + layer * 10 + 7 * Math.sin(x * 0.045 + layer) + 4 * Math.sin(x * 0.107) + rand(2);
            rect(tint, x, top, 1, horizon - top);
        }
    }
    for (let x = 186; x < width; ) {
        const w = 4 + rand(10),
            y = 107 - rand(18) + Math.floor((320 - x) / 12);
        rect(shadow, x, y, w, horizon - y);
        rect(shadow, x + 1, y - 2, w / 2, 2);
        for (let j = y + 3; j < 117; j += 4)
            for (let k = x + 1; k < x + w - 1; k += 3) if (rand(5) < 2) rect(rand(2) ? "#ffbe68" : "#e87856", k, j, 2);
        x += w + rand(3);
    }
    for (const x of [251, 293]) {
        const y = x === 251 ? 81 : 71;
        rect(shadow, x, y - 6, 3, 119 - y + 6);
        rect(shadow, x - 20, y, 33, 2);
        rect(shadow, x + 6, y + 1, 6, 4);
        rect(shadow, x - 16, y, 1, 10);
        for (let i = 0; i < 19; i++) rect(shadow, x - i, y - 7 + i * 0.34, 2);
        rect("#ff6357", x, y - 8, 2, 2);
    }
    for (let x = 0; x < 114; x++) {
        const y = 79 + x * 0.34 + Math.sin(x * 0.17) * 3 + rand(4);
        rect(shadow, x, y, 1, horizon - y + 3);
        if (x < 33 || x > 66) {
            const h = Math.floor((1 - x / 120) * (14 + rand(26)));
            for (let i = 1; i < h; i++) rect(shadow, x - i * 0.18, y - h + i, i * 0.36 + 1, 2);
        }
    }
    // Lighthouse.
    for (let i = 0; i < 42; i++) {
        const r = 4 + Math.floor(i / 11),
            band = i < 5 || (i >= 17 && i < 29);
        rect(band ? "#ad4143" : "#8485a0", 52 - r, 56 + i, 2 * r + 1);
        rect(band ? "#f36444" : "#ffe2af", 53, 56 + i, r);
    }
    for (const y of [66, 81, 89]) rect(shadow, 51, y, 2, 4);
    rect(shadow, 44, 53, 17, 3);
    rect(shadow, 47, 44, 11, 9);
    rect("#ff9642", 48, 46, 9, 6);
    rect(light, 50, 46, 6, 5);
    rect(shadow, 46, 43, 13, 2);
    for (let i = 0; i < 5; i++) rect(shadow, 52 - i, 39 + i, 1 + 2 * i);
    rect(shadow, 52, 34, 1, 6);
    rect(shadow, 36, 89, 16, 13);
    rect("#ffc370", 38, 92, 3, 3);
    rect("#ffc370", 43, 92, 3, 3);
    for (let i = 0; i < 6; i++) rect("#c45546", 40 - i, 84 + i, 9 + 2 * i);
    for (let i = 0; i < 42; i++) rect(shadow, rand(70), 99 + rand(15), rand(29) + 1, 9);

    const sea = ctx.createLinearGradient(0, horizon, 0, height);
    sea.addColorStop(0, night ? "#525495" : "#ef9376");
    sea.addColorStop(0.18, night ? "#253769" : "#38768a");
    sea.addColorStop(0.6, night ? "#132345" : "#174158");
    sea.addColorStop(1, "#09192e");
    ctx.fillStyle = sea;
    ctx.fillRect(0, horizon, width, height - horizon);
    for (let i = 0; i < 670; i++) {
        const x = rand(width),
            y = horizon + rand(81);
        const reflection = Math.abs(x - 202) < rand(23) + (y - horizon) * 0.15;
        const c = reflection ? (night ? "#94a9d9" : "#ffaf60") : rand(3) ? shadow : night ? "#4869ae" : "#61afb0";
        ctx.globalAlpha = reflection ? 0.75 : 0.43;
        rect(c, x, y, 2 + rand(15), 1 + rand(2));
    }
    ctx.globalAlpha = 1;
    for (let i = 0; i < 27; i++) rect(shadow, rand(67) - 18, 118 + rand(19), rand(35), 1 + rand(3));
    return ctx.canvas;
}

// Tug sprite, bow to starboard. Origin at the top left of the mast area.
function tug() {
    const ctx = surface();
    const { rect, oval } = brushes(ctx);
    const ink = "#08162b",
        rust = "#c33e2c",
        paint = "#ff652f",
        white = "#fff3c8";
    rect(ink, 23, 21, 12, 22);
    rect(paint, 25, 24, 8, 8);
    rect(ink, 21, 20, 16, 3);
    rect(ink, 57, 4, 2, 40);
    rect(ink, 49, 14, 18, 2);
    rect(white, 57, 2, 2, 3);
    rect(paint, 55, 5, 2, 6);
    rect(rust, 46, 6, 9, 5);
    rect(paint, 42, 5, 8, 5);
    rect(ink, 38, 23, 37, 21);
    rect(white, 40, 22, 33, 19);
    rect("#c29c83", 40, 23, 9, 18);
    rect(ink, 35, 20, 42, 4);
    rect(paint, 36, 20, 40, 2);
    rect(ink, 44, 25, 5, 13);
    for (const x of [51, 58, 65]) {
        rect(ink, x, 25, 6, 7);
        rect("#55abc1", x + 1, 26, 4, 4);
        rect("#cef2dc", x + 3, 26, 2, 2);
    }
    rect(paint, 50, 34, 23, 4);
    rect(ink, 32, 38, 50, 7);
    rect(white, 34, 39, 46, 4);
    for (let i = 0; i < 6; i++) rect(ink, 4 + i * 5, 36, 1, 8);
    rect(ink, 4, 36, 26);
    rect(ink, 2, 42, 99, 7);
    rect(ink, 84, 39, 20, 6);
    rect(ink, 92, 36, 15, 4);
    for (let i = 0; i < 15; i++) {
        const x = 3 + Math.floor(i * 0.65),
            w = 100 - i * 1.7;
        rect(ink, x, 47 + i, w);
        if (i < 11) rect(i < 7 ? paint : rust, x + 2, 47 + i, w - 4);
    }
    rect(white, 6, 46, 92);
    for (const x of [18, 36, 72, 89]) {
        oval(ink, x, 49, 5, 6);
        oval("#414356", x, 48, 3, 4);
        oval(ink, x, 49, 2, 3);
    }
    // Four lights echo the panes of the WinBoat mark.
    for (const x of [52, 57]) for (const y of [48, 52]) rect(white, x, y, 4, 3);
    rect(white, 100, 35, 3, 2);
    return ctx.canvas;
}

export function harbor(canvas: HTMLCanvasElement, night: boolean) {
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d", { alpha: false })!;
    const { rect, oval } = brushes(ctx);
    const base = landscape(night);
    const boat = tug();
    return (time: number) => {
        ctx.drawImage(base, 0, 0);
        const cycle = (time % 7) / 7;
        const intensity = 0.1 + 0.09 * Math.cos(cycle * Math.PI * 2);
        for (let i = 0; i < 94; i++) {
            ctx.globalAlpha = intensity * (1 - i / 94);
            const radius = 1 + i * 0.085;
            rect("#fffabe", 54 + i, 49 - radius + i * Math.sin(cycle * Math.PI * 2) * 0.14, 1, radius * 2);
        }
        ctx.globalAlpha = 1;
        for (let i = 0; i < 62; i++) {
            const k = (time * 0.6 + i * 0.349) % 1;
            const x = ((i * 79) % 320) - 14 * k,
                y = 122 + ((i * 31) % 76);
            const color = Math.abs(x - 207) < 26 ? "#fff4b3" : night ? "#819dd2" : "#a2e8db";
            rect(color, x, y, Math.sin(k * Math.PI) * (2 + (i % 8)));
        }
        if (night) {
            for (let i = 0; i < 10; i++) {
                ctx.globalAlpha = 0.5 + 0.5 * Math.sin(time * 2 + i);
                const x = (i * 123) % 310,
                    y = 6 + ((i * 33) % 43);
                rect("#fffadc", x - 1, y, 3);
                rect("#fffadc", x, y - 1, 1, 3);
            }
            ctx.globalAlpha = 1;
        } else {
            for (let i = 0; i < 3; i++) {
                const x = ((time * 4 + 109 + i * 17) % 340) - 10,
                    y = 37 + i * 6 + Math.sin(time + i) * 3;
                const flap = Math.round(Math.sin(time * 4 + i));
                rect("#17203a", x, y, 3);
                rect("#17203a", x - 2, y + flap, 2);
                rect("#17203a", x + 3, y + flap, 2);
            }
        }
        const x = Math.round(104 + Math.sin(time * 0.65) * 3);
        const y = Math.round(100 + Math.sin(time * 1.9) * 1.6);
        if (!night) {
            for (let i = 0; i < 6; i++) {
                const t = (time * 0.42 + i / 6) % 1;
                ctx.globalAlpha = (1 - t) * 0.78;
                oval("#ffefcf", x + 29 - 40 * t, y + 19 - 27 * t + Math.sin(8 * t) * 2, Math.round(2 + t * 6));
            }
            ctx.globalAlpha = 1;
        }
        for (let i = 0; i < 16; i++) {
            ctx.globalAlpha = 1 - i / 16;
            rect(i % 3 === 1 ? "#ab4a3c" : "#111932", x + 14 + Math.sin(time * 3 + i) * 5, y + 62 + i, 79 - i * 4);
        }
        ctx.globalAlpha = 1;
        ctx.drawImage(boat, x, y);
        for (let i = 0; i < 15; i++) {
            const t = (time * 0.8 + i * 0.17) % 1;
            rect("#8fd8cc", x + 92 - t * (night ? 86 : 140), y + 61 + (i % 5), 1 + (1 - t) * 8);
        }
    };
}
