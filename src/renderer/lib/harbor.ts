// Coordinates are pixels on the little 320 × 200 display. Draw the landscape once,
// then composite the moving sprites over that bitmap, independent of window size.
// The new display extends that original coordinate system to a resizable panorama.
const height = 222;
const horizon = 129;

function surface(width: number, rows = height) {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = rows;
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

// The wider panorama keeps the original pixel scale of the boat. Anchor the
// headlands to the window edges so the skyline can grow with the window.
function landscape(width: number, night: boolean) {
    const ctx = surface(width);
    const { rect, oval } = brushes(ctx);
    let seed = 5379;
    const rand = (n: number) => {
        seed = (seed * 16807) % 2147483647;
        return Math.floor((seed / 2147483647) * n);
    };
    const beacon = Math.round(width * 0.173);
    const sun = Math.round(width * 0.635);
    const ink = "#101329",
        pine = "#191c40",
        shadow = "#282750";
    const light = night ? "#bceaff" : "#ffe096";
    const sky = ctx.createLinearGradient(0, 0, 0, horizon);
    const colors = night
        ? ["#070e26", "#13234b", "#214480", "#357fba", "#78c7e5"]
        : ["#161a3d", "#413f85", "#9266ae", "#ed8495", "#ffba79"];
    colors.forEach((c, i) => sky.addColorStop(i / 4, c));
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, width, horizon);
    function glow(x: number, y: number, r: number, color: string) {
        const gradient = ctx.createRadialGradient(x, y, 1, x, y, r);
        gradient.addColorStop(0, color);
        gradient.addColorStop(1, color.slice(0, 7) + "00");
        ctx.fillStyle = gradient;
        ctx.fillRect(x - r, y - r, r * 2, r * 2);
    }
    glow(sun, 118, Math.min(182, width * 0.27), night ? "#559dff55" : "#ff9052c9");
    for (let i = 0; i < width * 0.37; i++) rect(rand(4) ? "#ffefd978" : "#fff6d9", rand(width), 14 + rand(64));
    const sy = night ? 71 : 103;
    const radius = night ? 20 : 26;
    glow(sun, sy, 100, night ? "#68d6ff66" : "#ffae45cf");
    oval("#ffffff0b", sun, sy, radius + 14);
    oval("#fffceb18", sun, sy, radius + 6);
    glow(sun, sy, 48, night ? "#b4edff88" : "#fff59bbb");
    oval(night ? "#dcf8ff" : "#fff9c2", sun, sy, radius);
    if (night) {
        for (let i = 0; i < 12; i++) oval("#ade0f5", sun - 11 + rand(19), sy - 12 + rand(23), 1 + rand(3));
    }

    // Sunlit cloud banks, with broken, stepped undersides.
    function cloud(x: number, y: number, size: number) {
        const tints = night
            ? ["#23437b", "#2a5790", "#4274aa", "#7eb6dc"]
            : ["#553e83", "#935494", "#e57794", "#ffb38f"];
        // Offset the silhouette for each band of reflected light.
        const lumps = Array.from({ length: 20 }, () => {
            const dx = rand(6 * size) - 3 * size;
            const r = Math.round((size - Math.abs(dx) * 0.23) * (0.38 + rand(8) / 10));
            return { dx, r };
        });
        for (let l = 3; l >= 0; l--) {
            for (const { dx, r } of lumps) {
                oval(tints[l], x + dx + l * 2, y + l * 2 - r, Math.round(r * 1.6), Math.max(1, r));
            }
            rect(tints[l], x - 3 * size - l * 4, y - 3 + l * 2, size * 6 + l * 9, 5);
        }
        for (let i = 0; i < 26; i++) {
            rect(tints[rand(4)], x + rand(8 * size) - 4 * size, y + rand(12) - 3, rand(2 * size) + 2, 1 + rand(2));
        }
    }
    cloud(width * 0.03, 64, 17);
    cloud(width * 0.32, 75, 8);
    cloud(width * 0.84, 64, 15);
    cloud(width * 0.97, 50, 14);
    for (let i = 0; i < width / 8; i++) {
        const x = rand(width),
            y = 82 + rand(33);
        rect(night ? "#6585be80" : y > 97 ? "#ffd095ae" : "#ffada98a", x, y, rand(29) + 3, 1 + rand(2));
    }
    // Distant ridges and the port across the water.
    const ridgeColors = night ? ["#396698", "#314c84", "#232e60"] : ["#c3688c", "#864f83", "#4e3a73"];
    for (let layer = 0; layer < 3; layer++) {
        let noise = 0;
        for (let x = 0; x < width; x++) {
            const d = Math.abs(x - sun) / width;
            noise = noise * 0.89 + (rand(5) - 2) * 0.6;
            const peak =
                Math.min(1, d * 4) *
                (32 + layer * 4 + Math.sin(x * 0.04 + layer * 3) * 11 + Math.sin(x * 0.093 + layer) * 4);
            const top = Math.round(horizon + layer * 10 - peak + noise);
            if (top < horizon) rect(ridgeColors[layer], x, top, 1, horizon - top);
        }
    }
    for (let x = Math.round(width * 0.72); x < width; ) {
        const w = rand(12) + 4;
        const y = horizon - 3 - rand(Math.min(37, 1 + (x - width * 0.72) / 3));
        const face = rand(2) ? shadow : pine;
        rect(face, x, y, w, horizon - y);
        rect(face, x + 1, y - 2, w / 2, 2);
        rect("#ba6380", x, y, 1, horizon - y);
        if (rand(4) === 0) rect(pine, x + 2, y - 8, 1, 8);
        for (let j = y + 2; j < horizon - 1; j += 3)
            for (let k = x + 2; k < x + w - 1; k += 3) {
                if (rand(5) < 2) rect(rand(2) ? light : "#db7894", k, j, 1 + rand(2));
            }
        x += w + rand(2);
    }
    for (const [x, y] of [
        [width * 0.8, 98],
        [width * 0.895, 79],
        [width * 0.94, 88],
    ]) {
        rect(pine, x, y - 8, 3, horizon - y + 8);
        rect(pine, x - 24, y, 38, 2);
        rect(ink, x + 6, y + 2, 8, 4);
        rect(ink, x - 19, y, 1, 12);
        rect(ink, x - 20, y + 11, 3, 2);
        for (let i = 0; i < 23; i++) rect(pine, x - i, y - 8 + i * 0.35, 2);
        rect("#ff765d", x, y - 9, 2);
    }
    for (let x = width * 0.69; x < width; x += 4) {
        rect(ink, x, horizon - rand(5), 5, 6);
        if (rand(4) === 0) rect(light, x, horizon - 3, 2);
    }
    function tree(x: number, y: number, h: number, color: string) {
        rect(color, x, y - h, 1, h);
        for (let i = 3; i < h; i++) {
            const r = Math.round((i * 0.13 + rand(2)) * (i % 6 < 2 ? 0.7 : 1));
            rect(color, x - r, y - h + i, r * 2 + 1, 2);
        }
    }
    for (let x = 0; x < width * 0.32; x += 2) {
        const y = Math.round(79 + Math.pow(x / (width * 0.32), 0.8) * 53 + 3 * Math.sin(x * 0.12));
        rect(pine, x, y, 2, horizon - y + 4);
        if (x < beacon - 18 || x > beacon + 11)
            tree(x, y, Math.round((1 - x / (width * 0.32)) * (18 + rand(36))), pine);
    }
    // Lighthouse.
    const bx = beacon,
        by = 62;
    for (let i = 0; i < 48; i++) {
        const r = 4 + Math.floor(i / 12),
            band = i < 5 || (i >= 18 && i < 29);
        rect(band ? "#8c304c" : "#686091", bx - r, by + i, 2 * r + 1);
        rect(band ? "#ea4d4b" : "#ffccc1", bx - 1, by + i, r + 2);
        rect(band ? "#ff8260" : "#ffecc5", bx + r - 1, by + i, 2);
    }
    for (const y of [71, 87, 98]) rect(ink, bx - 2, y, 2, 4);
    rect(ink, bx - 9, by - 3, 19, 3);
    rect(ink, bx - 8, by - 7, 17);
    for (let i = -8; i <= 8; i += 4) rect(ink, bx + i, by - 6, 1, 4);
    rect(ink, bx - 6, by - 14, 13, 11);
    rect("#ff933e", bx - 4, by - 13, 9, 9);
    rect("#ffffbc", bx - 2, by - 12, 6, 7);
    rect(ink, bx - 7, by - 15, 15, 2);
    for (let i = 0; i < 6; i++) rect(ink, bx - i, by - 21 + i, 1 + 2 * i);
    rect(ink, bx, by - 26, 1, 6);
    glow(bx, by - 9, 23, "#ffb537ab");
    for (const x of [bx - 23, bx + 7]) {
        rect(shadow, x, 102, 17, 10);
        for (let i = 0; i < 6; i++) rect("#aa394e", x + 4 - i, 96 + i, 9 + i * 2);
        for (let i = 0; i < 3; i++) rect(light, x + 2 + i * 5, 104, 2, 3);
    }
    for (let x = 0; x < width * 0.3; x++) {
        const y = Math.round(100 + x * 0.14 + Math.cos(x * 0.07) * 3 + rand(3));
        rect(ink, x, y, 1, horizon - y + 3);
        if (x < bx - 28 && rand(4) === 0) tree(x, y, 12 + rand(30), ink);
        if (rand(4) === 0) rect(shadow, x, y + rand(8), rand(9), rand(3));
    }
    const sea = ctx.createLinearGradient(0, horizon, 0, height);
    const water = night
        ? ["#4383ba", "#234984", "#172951", "#101933", "#0c1020"]
        : ["#e58198", "#674782", "#343269", "#1a2044", "#0c1020"];
    water.forEach((c, i) => sea.addColorStop([0, 0.13, 0.32, 0.63, 1][i], c));
    ctx.fillStyle = sea;
    ctx.fillRect(0, horizon, width, height - horizon);
    for (let i = 0; i < width * 3; i++) {
        const x = rand(width),
            d = rand(height - horizon);
        ctx.globalAlpha = 0.25 + rand(26) / 100;
        rect(rand(4) === 0 ? water[1] : ink, x, horizon + d, rand(22) + 3, 1 + rand(2));
    }
    ctx.globalAlpha = 1;
    // Broken reflections mirror the coast and the sky in narrow strips.
    for (let d = 0; d < 64; d++) {
        const offset = rand(3 + d * 0.5) - d * 0.25;
        ctx.globalAlpha = 0.92 * (1 - d / 64);
        ctx.drawImage(ctx.canvas, 0, horizon - 1 - Math.floor(d * 0.77), width, 1, offset, horizon + d, width, 1);
        if (rand(4) !== 0)
            rect(rand(3) ? light : "#ff886e", sun + rand(40 + d * 0.4) - 24 - d * 0.2, horizon + d, rand(24) + 2);
        if (rand(2)) rect(light, bx + rand(15) - 10, horizon + d, rand(8) + 1);
    }
    ctx.globalAlpha = 1;
    for (let i = 0; i < 70; i++) rect(ink, rand(width * 0.22) - 14, horizon + rand(11), rand(38) + 4, rand(3) + 1);
    return { base: ctx.canvas, beacon, sun };
}

// Tug sprite, bow to starboard. Origin at the top left of the mast area.
function tug() {
    const ctx = surface(110, 64);
    const { rect, oval } = brushes(ctx);
    const ink = "#0c1024",
        rust = "#b63046",
        paint = "#ff5744",
        white = "#ffefc8";
    rect(ink, 23, 21, 12, 22);
    rect(paint, 25, 24, 8, 8);
    rect(ink, 21, 20, 16, 3);
    rect(ink, 57, 4, 2, 40);
    rect(ink, 49, 14, 18, 2);
    rect(white, 57, 2, 2, 3);
    rect(paint, 55, 5, 2, 6);

    rect(ink, 38, 23, 37, 21);
    rect(white, 40, 22, 33, 19);
    rect("#999ab5", 40, 23, 9, 18);
    rect(ink, 35, 20, 42, 4);
    rect(paint, 36, 20, 40, 2);
    rect(ink, 44, 25, 5, 13);
    for (const x of [51, 58, 65]) {
        rect(ink, x, 25, 6, 7);
        rect("#ff9b47", x + 1, 26, 4, 4);
        rect("#ffefa1", x + 3, 26, 2, 2);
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
        oval("#464562", x, 48, 3, 4);
        oval(ink, x, 49, 2, 3);
    }
    // Four lights echo the panes of the WinBoat mark.
    for (const x of [52, 57]) for (const y of [48, 52]) rect(white, x, y, 4, 3);
    rect(white, 100, 35, 3, 2);
    return ctx.canvas;
}

export function harbor(canvas: HTMLCanvasElement, night: boolean) {
    const width = Math.max(460, Math.min(1800, Math.round((height * canvas.clientWidth) / canvas.clientHeight)));
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d", { alpha: false })!;
    const { rect, oval } = brushes(ctx);
    const { base, sun, beacon } = landscape(width, night);
    const boat = tug();
    return (time: number) => {
        ctx.drawImage(base, 0, 0);
        const cycle = (time * Math.PI) / 5;
        const beam = Math.cos(cycle);
        const reach = Math.round(beam * 142);
        for (let i = 0; i < Math.abs(reach); i++) {
            ctx.globalAlpha = 0.26 * (1 - i / Math.abs(reach));
            const r = 2 + i * 0.075;
            rect("#ffe6ab", beacon + i * Math.sign(reach), 53 - r - i * 0.055, 1, r * 2);
        }
        for (let i = 0; i < 19; i++) {
            ctx.globalAlpha = 0.5 + 0.5 * Math.sin(time * 1.6 + i);
            const x = (i * 191 + 11) % width,
                y = 21 + ((i * 33) % 48);
            rect("#fffdda", x - 1, y, 3);
            rect("#fffdda", x, y - 1, 1, 3);
        }
        ctx.globalAlpha = 1;
        for (let i = 0; i < width * 0.24; i++) {
            const k = (time * 0.52 + i * 0.349) % 1;
            const x = ((i * 79.7) % width) - 14 * k,
                y = horizon + 1 + ((i * 31) % 66);
            const reflected = Math.abs(x - sun) < 28 || Math.abs(x - beacon) < 9;
            ctx.globalAlpha = (1 - (y - horizon) / 68) * Math.sin(k * Math.PI);
            rect(reflected ? "#fff5bc" : night ? "#76e2ff" : "#ffc0bd", x, y, 2 + (i % 10));
        }
        ctx.globalAlpha = 1;
        if (!night)
            for (let i = 0; i < 5; i++) {
                const x = ((time * 5 + width * 0.34 + i * 14) % (width + 24)) - 12;
                const y = 55 + Math.sin(i * 1.5) * 6 + Math.sin(time + i) * 2;
                const flap = Math.round(Math.sin(time * 3 + i));
                rect("#272046", x, y, 3);
                rect("#272046", x - 2, y + flap, 2);
                rect("#272046", x + 3, y + flap, 2);
            }
        const x = Math.round(width / 2 - 55 + Math.sin(time * 0.55) * 4);
        const y = Math.round(105 + Math.sin(time * 1.7) * 1.5);
        if (!night) {
            for (let i = 0; i < 8; i++) {
                const t = (time * 0.34 + i / 8) % 1;
                ctx.globalAlpha = (1 - t) * 0.8;
                oval("#ffe3cb", x + 29 - 54 * t, y + 18 - 26 * t + Math.sin(8 * t) * 2, Math.round(2 + t * 5));
            }
        }
        for (let i = 0; i < 26; i++) {
            ctx.globalAlpha = 0.85 * (1 - i / 26);
            const dx = Math.round(x + Math.sin(time * 3 + i) * 5);
            ctx.drawImage(boat, 0, 60 - i, 110, 1, dx, y + 62 + i, 110, 1);
        }
        ctx.globalAlpha = 1;
        ctx.drawImage(boat, x, y);
        // A blue signal flag with the four white panes.
        rect("#11152d", x + 57, y - 10, 2, 14);
        rect("#ffde86", x + 57, y - 11, 2, 2);
        for (let i = 0; i < 21; i++) {
            const top = y - 8 + Math.round(Math.sin(time * 3 - i * 0.34) * i * 0.11);
            rect(i < 10 ? "#3371eb" : "#2651cd", x + 56 - i, top, 1, 13);
            if (i >= 6 && i <= 14 && i !== 10) {
                rect("#effaff", x + 56 - i, top + 2, 1, 4);
                rect("#effaff", x + 56 - i, top + 7, 1, 4);
            }
        }
        for (let i = 0; i < 26; i++) {
            const t = (time * 0.61 + i * 0.17) % 1;
            rect(i % 3 ? "#9886bb" : "#ffdbcb", x + 92 - t * (night ? 86 : 143), y + 60 + (i % 6), 1 + (1 - t) * 9);
        }
    };
}
