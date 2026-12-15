#!/usr/bin/env python3
"""Fetch the OpenStreetMap reference data for the v0.2.3 `hk_downtown` city.

The v0.2.3 roadmap (section 3, workstream C1) models the game's downtown on
**Sheung Wan -> Central -> Admiralty -> Wan Chai** on Hong Kong Island.  This
script pulls the real street / tram / building reference for the WGS84 envelope
`22.275 N .. 22.287 N, 114.152 E .. 114.178 E` from the public Overpass API and
caches the raw response so that **builds, tests and CI never need the network**:

    tools/cache/hk_osm_raw.json      <- this script (raw OSM elements + provenance)
    assets/maps/hk_downtown/metamap.json <- tools/build_hk_metamap.py (distilled)

Data licence: OpenStreetMap is (c) OpenStreetMap contributors and licensed under
the **Open Database License (ODbL) 1.0** — *not* CC0.  Any derived asset (the
distilled metamap included) stays ODbL; see
`assets/maps/hk_downtown/ATTRIBUTION.md`.

Usage
-----
    python3 tools/fetch_osm_hk.py              # fetch (or reuse a fresh cache)
    python3 tools/fetch_osm_hk.py --force      # ignore cache, refetch
    python3 tools/fetch_osm_hk.py --offline    # never touch the network
    python3 tools/fetch_osm_hk.py --endpoint https://overpass.kumi.systems/api/interpreter

Only the Python standard library is used, so the script runs in a bare CI image.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

# ---------------------------------------------------------------------------
# Envelope & cache contract
# ---------------------------------------------------------------------------

#: south, west, north, east — the roadmap's WGS84 reference envelope.
ENVELOPE = (22.275, 114.152, 22.287, 114.178)

#: Cache file (committed; the builder and CI read this instead of the network).
CACHE_PATH = Path(__file__).resolve().parent / "cache" / "hk_osm_raw.json"

#: Cache format marker, bumped when the element shape changes.
CACHE_FORMAT = "gtcsa.hk_osm_raw/1"

#: Overpass mirrors, tried in order.  The first one that answers with JSON wins.
ENDPOINTS = (
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass-api.de/api/interpreter",
    "https://overpass.monicz.dev/api/interpreter",
)

#: Query tiles.  The full envelope times out on loaded mirrors, so it is split
#: into four quadrants which are merged back into one element list.
TILES = (
    (22.2750, 114.1520, 22.2815, 114.1650),
    (22.2750, 114.1650, 22.2815, 114.1780),
    (22.2815, 114.1520, 22.2870, 114.1650),
    (22.2815, 114.1650, 22.2870, 114.1780),
)

#: Road / tram query: full geometry so the builder can derive centrelines.
ROAD_QUERY = """
[out:json][timeout:120];
(
  way["highway"]({south},{west},{north},{east});
  way["railway"="tram"]({south},{west},{north},{east});
);
out tags geom;
""".strip()

#: Building query: tags + centroid only.  The city builder only needs the
#: per-chunk building-lot census and the storey count, not full footprints.
BUILDING_QUERY = """
[out:json][timeout:120];
way["building"]({south},{west},{north},{east});
out tags center;
""".strip()

REQUEST_TIMEOUT_SECS = 240
REQUEST_ATTEMPTS = 3
USER_AGENT = "GTCSA-v023-city-c1/1.0 (level design reference pipeline; ODbL)"


# ---------------------------------------------------------------------------
# Fetching
# ---------------------------------------------------------------------------


def _post(endpoint: str, query: str) -> dict:
    """POST one Overpass query and return the parsed JSON document."""
    body = urllib.parse.urlencode({"data": query}).encode("utf-8")
    request = urllib.request.Request(
        endpoint,
        data=body,
        headers={
            "User-Agent": USER_AGENT,
            "Content-Type": "application/x-www-form-urlencoded",
            "Accept": "application/json",
        },
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=REQUEST_TIMEOUT_SECS) as response:
        payload = response.read()
    document = json.loads(payload)
    if "elements" not in document:
        raise ValueError(f"{endpoint} answered without an elements array")
    return document


def _fetch_query(query: str, endpoints: tuple[str, ...]) -> tuple[dict, str]:
    """Fetch one query, walking the endpoint list and retrying transient errors."""
    errors: list[str] = []
    for endpoint in endpoints:
        for attempt in range(1, REQUEST_ATTEMPTS + 1):
            try:
                document = _post(endpoint, query)
                return document, endpoint
            except (urllib.error.URLError, urllib.error.HTTPError, ValueError, OSError) as error:
                errors.append(f"{endpoint} attempt {attempt}: {error}")
                time.sleep(1.5 * attempt)
    raise RuntimeError("every Overpass endpoint failed:\n  " + "\n  ".join(errors))


def fetch_raw(endpoints: tuple[str, ...] = ENDPOINTS) -> dict:
    """Fetch every tile and merge the elements into one raw cache document."""
    elements: dict[tuple[str, int], dict] = {}
    endpoints_used: set[str] = set()
    tile_census = []
    for index, (south, west, north, east) in enumerate(TILES, start=1):
        bbox = {"south": south, "west": west, "north": north, "east": east}
        for label, template in (("roads", ROAD_QUERY), ("buildings", BUILDING_QUERY)):
            print(f"[osm] tile {index}/{len(TILES)} {label} {south},{west},{north},{east}", flush=True)
            document, endpoint = _fetch_query(template.format(**bbox), endpoints)
            endpoints_used.add(endpoint)
            added = 0
            for element in document.get("elements", []):
                key = (element.get("type", ""), element.get("id", 0))
                if key in elements:
                    continue
                elements[key] = element
                added += 1
            tile_census.append(
                {
                    "tile": index,
                    "layer": label,
                    "bbox": [south, west, north, east],
                    "endpoint": endpoint,
                    "elements": len(document.get("elements", [])),
                    "new_elements": added,
                    "timestamp": document.get("osm3s", {}).get("timestamp_osm_base"),
                }
            )
    ordered = [elements[key] for key in sorted(elements)]
    return {
        "format": CACHE_FORMAT,
        "generator": "tools/fetch_osm_hk.py",
        "fetched_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "source": {
            "name": "OpenStreetMap",
            "license": "ODbL-1.0",
            "license_url": "https://opendatacommons.org/licenses/odbl/1-0/",
            "copyright": "© OpenStreetMap contributors",
            "attribution_url": "https://www.openstreetmap.org/copyright",
            "endpoints": sorted(endpoints_used),
        },
        "envelope": {
            "south": ENVELOPE[0],
            "west": ENVELOPE[1],
            "north": ENVELOPE[2],
            "east": ENVELOPE[3],
            "crs": "EPSG:4326",
        },
        "queries": {"roads": ROAD_QUERY, "buildings": BUILDING_QUERY},
        "tiles": tile_census,
        "elements": ordered,
    }


# ---------------------------------------------------------------------------
# Cache IO
# ---------------------------------------------------------------------------


def load_cache(path: Path = CACHE_PATH) -> dict:
    with path.open("r", encoding="utf-8") as handle:
        document = json.load(handle)
    if document.get("format") != CACHE_FORMAT:
        raise SystemExit(f"{path} has format {document.get('format')!r}, expected {CACHE_FORMAT!r}")
    return document


def save_cache(document: dict, path: Path = CACHE_PATH) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(document, indent=1, ensure_ascii=False, sort_keys=False)
    path.write_text(text + "\n", encoding="utf-8")


def describe(document: dict) -> str:
    counts: dict[str, int] = {}
    highways = 0
    trams = 0
    buildings = 0
    named = 0
    for element in document.get("elements", []):
        counts[element.get("type", "?")] = counts.get(element.get("type", "?"), 0) + 1
        tags = element.get("tags") or {}
        if tags.get("highway"):
            highways += 1
            if tags.get("name"):
                named += 1
        if tags.get("railway") == "tram":
            trams += 1
        if tags.get("building"):
            buildings += 1
    envelope = document["envelope"]
    return (
        f"cache elements={len(document.get('elements', []))} {counts} "
        f"highways={highways} named_highways={named} tram_ways={trams} buildings={buildings} "
        f"bbox=({envelope['south']},{envelope['west']},{envelope['north']},{envelope['east']}) "
        f"fetched={document.get('fetched_utc')} license={document['source']['license']}"
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--force", action="store_true", help="refetch even when a cache exists")
    parser.add_argument("--offline", action="store_true", help="never touch the network; verify the cache only")
    parser.add_argument(
        "--endpoint",
        action="append",
        default=None,
        help="Overpass interpreter URL (repeatable); defaults to the built-in mirror list",
    )
    parser.add_argument("--cache", type=Path, default=CACHE_PATH, help="cache output path")
    args = parser.parse_args(argv)

    if args.offline:
        document = load_cache(args.cache)
        print(f"[osm] offline mode: {args.cache} ({args.cache.stat().st_size / 1024:.0f} KiB)")
        print("[osm] " + describe(document))
        return 0

    if args.cache.exists() and not args.force:
        document = load_cache(args.cache)
        print(f"[osm] reusing {args.cache} ({args.cache.stat().st_size / 1024:.0f} KiB); pass --force to refetch")
        print("[osm] " + describe(document))
        return 0

    endpoints = tuple(args.endpoint) if args.endpoint else ENDPOINTS
    try:
        document = fetch_raw(endpoints)
    except RuntimeError as error:
        print(f"[osm] fetch failed: {error}", file=sys.stderr)
        if args.cache.exists():
            print(f"[osm] keeping the existing {args.cache}; builds stay offline-safe", file=sys.stderr)
            print("[osm] " + describe(load_cache(args.cache)), file=sys.stderr)
            return 1
        print(
            "[osm] no cache available. Run tools/build_hk_metamap.py --allow-synthetic to build the "
            "document from the deterministic local grid fallback instead.",
            file=sys.stderr,
        )
        return 2

    save_cache(document, args.cache)
    print(f"[osm] wrote {args.cache} ({args.cache.stat().st_size / 1024:.0f} KiB)")
    print("[osm] " + describe(document))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
