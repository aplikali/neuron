// Run with node --test tools/probes/test_tartarus_points.mjs. No files outside the repo.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const html = read("tartarus_points.html");
const [parser, ui] = [...html.matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g)].map(m => m[1]);
const {points, summary, buttons} = vm.runInNewContext(parser + "\n({points, summary, buttons})");
const target = {bus: 3, device: 9, key: 23, layer: 0};

function capture(...frames) {
    const header = Buffer.alloc(24);
    header.writeUInt32LE(0xa1b2c3d4);
    header.writeUInt16LE(2, 4);
    header.writeUInt16LE(4, 6);
    header.writeUInt32LE(65535, 16);
    header.writeUInt32LE(249, 20);
    const data = Buffer.concat([header, ...frames.flatMap(frame => {
        const record = Buffer.alloc(16);
        record.writeUInt32LE(frame.length, 8);
        record.writeUInt32LE(frame.length, 12);
        return [record, frame];
    })]);
    return Uint8Array.from(data).buffer;
}

function request({prefix = false, profile = 1, layer = 0, key = 49, press = 76, release = 70,
                  size = 80, count = 2, command = 0x12, data = [0, 0x42]} = {}) {
    const packet = Buffer.alloc(prefix ? 127 : 126);
    packet[0] = 28;
    packet[17] = 3;
    packet[19] = 9;
    packet[22] = 2;
    packet[23] = packet.length - 28;
    packet.set([0x21, 9, 0, 3, 3, 0, packet.length - 36, 0], 28);
    const r = packet.subarray(-90);
    r.set([0, 31, 0, 0, 0, size, 2, command, profile, key, layer, press, release, 2, count, ...data]);
    r[88] = r.subarray(2, 88).reduce((a, b) => a ^ b);
    return packet;
}

test("the printed numbers follow the device model, including noncontiguous keys", () => {
    const {inputs} = JSON.parse(read("../../crates/neuron-devices/models/razer-tartarus-v2-pro.json"));
    assert.deepEqual([...buttons], inputs.filter(i => /^key_\d+$/.test(i.id)).map(i => i.button));
});

test("supports both envelope sizes, repeated reports and raw zeroes in packet order", () => {
    const buf = capture(Buffer.from("ignored"), request({prefix:true}), request({profile:4, size:9}),
        request({press:0, release:255}));
    new DataView(buf).setUint32(0, 0xa1b23c4d, true);
    assert.deepEqual(structuredClone(points(buf, target)), {invalid:0, rows:[
        {packet:2, profile:1, press:76, release:70},
        {packet:3, profile:4, press:76, release:70},
        {packet:4, profile:1, press:0, release:255}
    ]});
});

test("never returns unrelated controls, mappings, interrupt data, reads or other addresses", () => {
    const ignored = [request({key:50}), request({layer:1}), request({command:0x92}), request({command:0x0d})];
    for (const offset of [0,16,17,19,21,22,23,27,28,29,30,31,32,33,34,36]) {
        const frame = request({prefix:true});
        frame[offset] ^= 1;
        ignored.push(frame);
    }
    assert.equal(points(capture(...ignored), target).rows.length, 0);
    const read = data => points(capture(request({layer:1, data})), {...target,layer:1});
    assert.deepEqual(read([0, 0x33]), read([0xff, 0x41]));
    assert.equal(read([0, 0x33]).rows.length, 1);
});

test("bad checksums, headers, lengths and padding cannot yield thresholds", () => {
    const bad = [request({profile:5}), request({size:8}), request({count:6}),
        request({count:1}), request({data:[0,0x42,1]})];
    for (const offset of [0,2,3,4,88,89]) {
        const frame = request();
        frame[36+offset] ^= 1;
        bad.push(frame);
    }
    assert.deepEqual(structuredClone(points(capture(...bad), target)), {rows:[], invalid:bad.length});
});

test("rejects malformed or oversized captures without returning partial results", () => {
    for (const offset of [0,4,6,20,32,36]) {
        const buf = capture(request());
        new Uint8Array(buf)[offset] ^= 1;
        assert.throws(() => points(buf, target));
    }
    const buf = capture(request(), request());
    for (const n of [0, 23, 26, 148, 153, buf.byteLength-1]) assert.throws(() => points(buf.slice(0,n), target));
    assert.throws(() => points(capture(...Array(257).fill(request())), target));
    for (const arg of [{bus:0}, {device:65536}, {key:0}, {layer:2}]) {
        assert.throws(() => points(buf, {...target,...arg}));
    }
});

test("only compares unambiguous values for the same profile", () => {
    const a = points(capture(request(), request({profile:4})), target);
    const b = points(capture(request({press:127,release:121})), target);
    assert.match(summary(a, b, target), /Modification 76 \/ 70 · Retour 127 \/ 121/);
    assert.match(summary(a, b, target), /Profil 4 · profil absent/);
    const multi = points(capture(request(), request({press:80})), target);
    assert.match(summary(multi, b, target), /plusieurs couples/);
    assert.doesNotMatch(summary(multi, b, target), /· Retour /);
    assert.match(summary(a, points(capture(),target),target), /incomplète/);
});

test("compares the live copy separately from matching stored slots", () => {
    const a = points(capture(request(), request({profile:0, press:80})), target);
    const b = points(capture(request({profile:0, press:90}), request()), target);
    const text = summary(a, b, target);
    assert.match(text, /Copie active .*Modification 80 . 70 · Retour 90 . 70/);
    assert.match(text, /Profil 1 · mêmes seuils/);
    assert.equal(a.invalid + b.invalid, 0);
});

test("skips snap-limited bulk packets but refuses truncated feature report candidates", () => {
    const buf = capture(request({press:20}), request());
    const view = new DataView(buf);
    view.setUint32(36, 65536, true);
    assert.deepEqual(points(buf, target).rows.map(r => r.press).join(), "76");
    view.setUint32(36, 127, true);
    assert.throws(() => points(buf, target), /tronqué/);
});

test("a rejected request prevents a conclusion from partial data", () => {
    const bad = request();
    bad[36 + 88] ^= 1;
    const mixed = points(capture(request(), bad), target);
    const good = points(capture(request({press:127})), target);
    for (const [a,b] of [[mixed,good], [good,mixed]]) {
        const text = summary(a, b, target);
        assert.match(text, /Comparaison incomplète/);
        assert.match(text, /Demandes valides 1 · Rejetées 1/);
        assert.doesNotMatch(text, /· Retour |mêmes seuils/);
    }
    assert.throws(() => points(capture(...Array(257).fill(bad)), target));
});

test("changing fields during asynchronous reads clears the old selection and results", async () => {
    const handlers = {};
    const submitButton = {};
    const form = {addEventListener: (name, f) => handlers[name] = f, querySelector: () => submitButton};
    const fields = Object.fromEntries(Object.entries(target).map(([k,v]) => [k, {value:String(v)}]));
    fields.key.add = () => {};
    fields.result = {textContent:"initial", classList:{toggle(){}}};
    fields.select = {addEventListener(){}};
    fields.change = {files:[{arrayBuffer: async () => capture(request())}]};
    fields.undo = {files:[{arrayBuffer: async () => capture(request({press:127}))}]};
    const document = {querySelector: () => form, getElementById: id => fields[id]};
    vm.runInNewContext(parser + "\n" + ui, {document, Option: class {}});
    const submit = () => handlers.submit({preventDefault(){}});
    const pending = submit();
    handlers.input();
    await pending;
    assert.equal(fields.result.textContent, "initial");
    assert.equal(fields.select.disabled, true);
    assert.equal(submitButton.disabled, false);
    const stale = submit();
    handlers.reset();
    const original = fields.undo;
    let finish;
    fields.undo = {files:[{arrayBuffer: () => new Promise(resolve => { finish = resolve; })}]};
    const current = submit();
    await stale;
    assert.equal(submitButton.disabled, true);
    finish(capture(request({press:127})));
    await current;
    fields.undo = original;
    assert.equal(submitButton.disabled, false);
    assert.match(fields.result.textContent, /Modification 76 \/ 70 · Retour 127 \/ 70/);
    assert.equal(fields.select.disabled, false);
    fields.undo = fields.change;
    await submit();
    assert.match(fields.result.textContent, /identiques/);
    assert.equal(fields.select.disabled, true);
    fields.undo = {files:[{arrayBuffer: async () => { throw Error("private.pcap"); }}]};
    await submit();
    assert.doesNotMatch(fields.result.textContent, /private/);
});
