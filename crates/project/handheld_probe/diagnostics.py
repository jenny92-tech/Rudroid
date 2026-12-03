"""Read-only, two-sample device performance reports from the shared POSIX probe."""
from __future__ import annotations

import ipaddress
import json
import re
from pathlib import Path


def parse_sections(text):
    sections = {}
    for line in text.splitlines():
        if line.startswith("@@\t"):
            _, name, source = line.split("\t", 2)
            sections[name] = current = {"source": source, "lines": []}
        elif line.strip() and sections:
            current["lines"].append(line.strip())
    return sections


class Facts:
    def __init__(self, sections):
        self.sections = sections

    def source(self, key):
        return self.sections.get(key, {}).get("source", key)

    def lines(self, key):
        return [v for v in self.sections.get(key, {}).get("lines", []) if not v.startswith("!!")]

    def value(self, key):
        return next(iter(self.lines(key)), None)

    def reason(self, key):
        lines = self.sections.get(key, {}).get("lines", [])
        return next((v[3:] for v in lines if v.startswith("!! ")), "field absent or unsupported")

    def field(self, key, value, unit, reason=None):
        result = {"value": value, "unit": unit, "source": self.source(key)}
        if value is None:
            result["reason"] = reason or self.reason(key)
        return result


def number(value):
    if value is not None and re.fullmatch(r"[0-9]+", value):
        return int(value)
    return None


def cpu_list(text):
    if not text:
        return None
    intervals = []
    for part in text.split(","):
        match = re.fullmatch(r"(\d+)(?:-(\d+))?", part)
        if not match:
            return None
        a, b = int(match[1]), int(match[2] or match[1])
        if b < a or (intervals and a <= intervals[-1][1]):
            return None
        intervals.append((a, b))
    return sum(b - a + 1 for a, b in intervals)


def cpu_times(line):
    fields = (line or "").split()
    if len(fields) < 5 or fields[0] != "cpu":
        return None
    ticks = [number(field) for field in fields[1:9]]
    if None in ticks:
        return None
    return sum(ticks), ticks[3] + (ticks[4] if len(ticks) > 4 else 0)


def cpu_report(facts):
    before = cpu_times(facts.value("begin.cpu"))
    after = cpu_times(facts.value("end.cpu"))
    ticks = after[0] - before[0] if before and after else None
    idle = after[1] - before[1] if before and after else None
    busy = round(100 * (ticks - idle) / ticks, 2) if ticks and 0 <= idle <= ticks else None
    cpu = {"utilization": facts.field("end.cpu", busy, "%", "no valid paired CPU counters")}
    for which in ("present", "online"):
        key = "cpu." + which
        cpu[which] = facts.field(key, cpu_list(facts.value(key)), "logical CPUs")
        cpu[which]["range"] = facts.value(key)
    if cpu["online"]["value"] is None:
        names = [s.split()[0] for s in facts.lines("end.cpu_fields") if re.match(r"^cpu\d+\s", s)]
        if names:
            cpu["online"] = facts.field("end.cpu_fields", len(names), "logical CPUs")
    cpu["frequencies"] = []
    for key in sorted(k for k in facts.sections if k.startswith("end.freq.") and k.endswith(".kHz")):
        policy = key.split(".")[2]
        item = {"policy": policy, "cpus": facts.value(f"end.freq.{policy}.cpus")}
        for point in ("begin", "end"):
            k = f"{point}.freq.{policy}.kHz"
            item[point] = facts.field(k, number(facts.value(k)), "kHz")
        cpu["frequencies"].append(item)
    if not cpu["frequencies"]:
        cpu["frequency_reason"] = "no readable cpufreq policies"
    return cpu, ticks


def gpu_report(facts):
    ids = {k[len("end.gpu."):].rsplit(".", 1)[0] for k in facts.sections if k.startswith("end.gpu.")}
    devices = []
    for ident in sorted(ids):
        gpu = {"device": ident}
        for field in ("model", "driver"):
            k = f"gpu.{ident}.{field}"
            if field == "driver" and k not in facts.sections:
                k = f"drm.{ident}.driver"
            gpu[field] = facts.field(k, facts.value(k), "text")
        for point in ("begin", "end"):
            prefix = f"{point}.gpu.{ident}."
            freq = prefix + "freq"
            scale = 1
            if freq not in facts.sections and prefix + "mhz" in facts.sections:
                freq, scale = prefix + "mhz", 1_000_000
            hz = number(facts.value(freq))
            load = prefix + "load"
            raw = facts.value(load)
            matched = re.fullmatch(r"(\d+)(?:%|@(\d+)Hz)?", raw or "")
            percent = int(matched[1]) if matched else None
            if percent is None:
                load = prefix + "util"
                percent = number(facts.value(load))
            if percent is not None and percent > 100:
                percent = None
            gpu[point] = {"frequency": facts.field(freq, hz * scale if hz is not None else None, "Hz"),
                          "load": facts.field(load, percent, "%")}
            if raw:
                gpu[point]["driver_load_raw"] = raw
            if matched and matched[2]:
                gpu[point]["load_clock"] = facts.field(prefix + "load", int(matched[2]), "Hz")
        devices.append(gpu)
    drivers = {k.split(".")[1]: facts.value(k) for k in facts.sections if k.startswith("drm.")}
    result = {"devices": devices, "drm_drivers": drivers, "sampling": "two driver readings at the CPU window endpoints"}
    if not devices:
        result["reason"] = "no GPU utilization or frequency provider exposed by devfreq/DRM"
    return result


def kib_fields(facts, key, names):
    values = {}
    for row in facts.lines(key):
        match = re.fullmatch(r"([A-Za-z_]+):\s+(\d+)\s+kB", row)
        if match and int(match[2]) <= 2**64 - 1:
            values[match[1]] = int(match[2])
    return {name: facts.field(key, values.get(name), "KiB") for name in names}


def process_report(facts, pid, ticks, online):
    result = {"pid": pid}
    samples = []
    for point in ("begin", "end", "final"):
        words = (facts.value(point + ".pid") or "").split()
        samples.append(list(map(int, words)) if len(words) == 5 and all(w.isdigit() for w in words) else None)
    if None in samples or len({s[0] for s in samples}) != 1:
        result["reason"] = "process exited, PID changed, access denied or invalid /proc/PID/stat"
        return result
    begin, end, _ = samples
    result["start_ticks"] = facts.field("end.pid", end[0], "clock ticks since boot")
    for name, index in (("minor_faults", 1), ("major_faults", 2)):
        result[name] = facts.field("end.pid", end[index], "faults since process start")
        delta = end[index] - begin[index]
        result[name + "_delta"] = facts.field("end.pid", delta if delta >= 0 else None, "faults in window")
    active = sum(end[3:]) - sum(begin[3:])
    percent = round(100 * active * online / ticks, 2) if ticks and ticks > 0 and online and active >= 0 else None
    result["cpu"] = facts.field("end.pid", percent, "% of one logical CPU", "paired system/process CPU counters required")
    result["status"] = kib_fields(facts, "pid.status", ("VmRSS", "RssAnon", "RssFile", "RssShmem", "VmSwap"))
    result["rollup"] = kib_fields(facts, "pid.rollup", ("Rss", "Pss", "Pss_Anon", "Pss_File", "Pss_Shmem",
                                     "Private_Clean", "Private_Dirty", "Private_Hugetlb", "Anonymous", "Swap", "SwapPss"))
    private = [result["rollup"][key]["value"] for key in ("Private_Clean", "Private_Dirty")]
    result["private_clean_plus_dirty"] = facts.field("pid.rollup", sum(private) if None not in private else None, "KiB")
    return result


def network_report(facts):
    links = {}
    for row in facts.lines("ip.link"):
        m = re.match(r"\d+: ([^:@]+)(?:@[^:]+)?: <([^>]*)>", row)
        if m:
            links[m[1]] = {"flags": m[2].split(","), "addresses": []}
    addresses = "ip.address"
    entries = []
    for row in facts.lines(addresses):
        words = row.split()
        if len(words) >= 4 and words[2] in ("inet", "inet6") and not ({"tentative", "dadfailed"} & set(words)):
            if not re.search(r"\bvalid_lft 0sec\b", row):
                entries.append((words[1].split("@")[0], words[3], words[words.index("scope") + 1] if "scope" in words else None))
    if not facts.lines(addresses) and facts.lines("ifconfig"):
        addresses = "ifconfig"
        interface = None
        for row in facts.lines("ifconfig"):
            m = re.match(r"([^\s:]+):?\s+(?:flags=|Link encap:)", row)
            if m:
                interface = m[1]
                links.setdefault(interface, {"flags": [], "addresses": []})
            for addr in re.finditer(r"\binet6? (?:addr:\s*)?([0-9a-fA-F:.]+(?:/\d+)?)", row):
                if interface:
                    entries.append((interface, addr[1], None))
    for iface, addr, scope in entries:
        try:
            address = ipaddress.ip_interface(addr)
        except ValueError:
            continue
        links.setdefault(iface, {"flags": [], "addresses": []})["addresses"].append(
            {"address": addr, "family": f"IPv{address.version}", "scope": scope})
    routes = {}
    for version in (4, 6):
        k = f"ip.route{version}"
        rows = facts.lines(k)
        if k in facts.sections and not any(x.startswith("!!") for x in facts.sections[k]["lines"]):
            routes[f"IPv{version}"] = facts.field(k, rows, "routes")
            continue
        k = f"route{version}.proc"
        parsed = []
        for line in facts.lines(k):
            parts = line.split()
            try:
                if version == 4 and len(parts) >= 8 and parts[1] == "00000000" and parts[7] == "00000000" and int(parts[3],16) & 1:
                    gateway = ipaddress.IPv4Address(bytes.fromhex(parts[2])[::-1])
                    parsed.append(f"default via {gateway} dev {parts[0]}")
                if version == 6 and len(parts) >= 10 and parts[0] == "0"*32 and parts[1] == "00" and int(parts[8],16) & 1 and not int(parts[8],16) & 0x200:
                    parsed.append(f"default via {ipaddress.IPv6Address(int(parts[4],16))} dev {parts[-1]}")
            except ValueError:
                continue
        value = parsed if k in facts.sections and not any(x.startswith("!!") for x in facts.sections[k]["lines"]) else None
        routes[f"IPv{version}"] = facts.field(k, value, "routes")
    return {"interfaces": facts.field(addresses, links or None, "interface inventory"), "default_routes": routes}


def checks(report):
    results = {}
    network = report["network"]["interfaces"]["value"]
    routable = bool(network and any(addr["scope"] != "host" and not ipaddress.ip_interface(addr["address"]).ip.is_loopback
                                    for interface in network.values() for addr in interface["addresses"]))
    results["non_loopback_address"] = "present" if routable else "none observed"
    cpu = report["cpu"]
    results["cpu_window"] = "measured" if cpu["utilization"]["value"] is not None else "unavailable"
    gpu = report["gpu"]["devices"]
    results["gpu_load_pair"] = ("measured" if any(all(d[p]["load"]["value"] is not None for p in ("begin", "end"))
                                                   for d in gpu) else "unavailable")
    memory = report["memory"]
    for name, available, total in (("memory", "MemAvailable", "MemTotal"), ("swap", "SwapFree", "SwapTotal")):
        values = (memory[available]["value"], memory[total]["value"])
        if None in values:
            results[name] = "unavailable"
        else:
            results[name] = "consistent" if values[0] <= values[1] else "counter exceeds total"
    if "process" in report:
        pss = report["process"].get("rollup", {}).get("Pss", {}).get("value")
        results["process_pss"] = "measured" if pss is not None else "unavailable"
    return results


def make_report(text, target, interval, pid):
    facts = Facts(parse_sections(text))
    cpu, ticks = cpu_report(facts)
    memory = kib_fields(facts, "memory", ("MemTotal", "MemAvailable", "MemFree", "SwapTotal", "SwapFree"))
    tools = facts.lines("core")
    try:
        elapsed = round(float(facts.value("end.uptime").split()[0]) - float(facts.value("begin.uptime").split()[0]), 3)
        if elapsed <= 0:
            elapsed = None
    except (AttributeError, ValueError, IndexError):
        elapsed = None
    result = {"format": 1, "transport": target, "os": facts.lines("os"), "kernel": facts.value("kernel"),
              "sample": {"start_utc": facts.value("time.start"), "end_utc": facts.value("time.end"),
                         "requested_seconds": interval, "elapsed": facts.field("end.uptime", elapsed, "s", "uptime unavailable")},
              "network": network_report(facts), "cpu": cpu, "gpu": gpu_report(facts), "memory": memory,
              "core": {"tools_in_path": tools, "permission": "unverified", "generated": False,
                       "detail": "No core requested. An explicit dump may fail or leave sensitive temporary files."}}
    if pid is not None:
        result["process"] = process_report(facts, pid, ticks, cpu["online"]["value"])
    result["checks"] = checks(result)
    return result


def readable(report):
    lines = ["# Handheld diagnostics", ""]
    def show(label, obj, depth=0):
        if isinstance(obj, dict) and "value" in obj and not isinstance(obj["value"], (dict, list)):
            value = obj["value"] if obj["value"] is not None else "unavailable (" + obj["reason"] + ")"
            lines.append("  " * depth + f"- {label} = {value} {obj['unit']}  [{obj['source']}]")
        elif isinstance(obj, dict):
            lines.append("  " * depth + "- " + label)
            for key, value in obj.items():
                show(str(key), value, depth + 1)
        elif isinstance(obj, list) and any(isinstance(x, dict) for x in obj):
            lines.append("  " * depth + "- " + label)
            for index, value in enumerate(obj):
                show(str(index + 1), value, depth + 1)
        else:
            display = json.dumps(obj, ensure_ascii=False) if isinstance(obj, list) else str(obj)
            lines.append("  " * depth + f"- {label} = {display}")
    for name, group in report.items():
        show(name, group)
    return "\n".join(lines) + "\n"


def collect(transport, seconds=1, pid=None):
    if not 1 <= seconds <= 10 or (pid is not None and pid <= 0):
        raise ValueError("sampling interval must be 1..10 seconds and PID must be positive")
    argv = ["device-facts", str(seconds)]
    if pid is not None:
        argv.append(str(pid))
    observations = transport.agent(argv)
    if observations.returncode:
        raise ValueError(observations.text_stderr() or f"device probe failed ({observations.returncode})")
    report = make_report(observations.text_stdout(), transport.describe(), seconds, pid)
    if not report["sample"]["start_utc"]:
        raise ValueError("device probe returned no sampling timestamp")
    return report


def write_report(report, directory: Path):
    (directory / "device-diagnostics.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    (directory / "device-diagnostics.md").write_text(readable(report))
