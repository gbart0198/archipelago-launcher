"""
Archipelago Rune Launcher discovery bridge.

Registers a single HIDDEN component ("Rune Launcher Bridge Export") without
defining any AutoWorld subclass, so it never pollutes templates, generation,
or WebHost game lists.
"""

from __future__ import annotations

import hashlib
import json
import os
import pkgutil
import tempfile
import textwrap
import time
from typing import Any
from urllib.parse import urlparse

from worlds.LauncherComponents import Component, SuffixIdentifier, Type, components, icon_paths

BRIDGE_COMPONENT_NAME = "Rune Launcher Bridge Export"
BRIDGE_VERSION = 2


def _resolve_icon(icon_key: str, icons_dir: str) -> str | None:
    raw = icon_paths.get(icon_key) or icon_paths.get("icon")
    if not raw:
        return None
    if raw.startswith("ap:"):
        spec = raw[3:]
        if "/" not in spec:
            return None
        module_name, rel_path = spec.split("/", 1)
        try:
            data = pkgutil.get_data(module_name, rel_path)
        except Exception:
            data = None
        if not data:
            return None
        os.makedirs(icons_dir, exist_ok=True)
        digest = hashlib.blake2b(data, digest_size=16).hexdigest()
        ext = os.path.splitext(rel_path)[1] or ".png"
        out_path = os.path.join(icons_dir, f"{digest}{ext}")
        if not os.path.exists(out_path):
            fd, tmp_path = tempfile.mkstemp(dir=icons_dir, prefix=".icon-", suffix=ext)
            try:
                with os.fdopen(fd, "wb") as f:
                    f.write(data)
                os.replace(tmp_path, out_path)
            except Exception:
                try:
                    os.unlink(tmp_path)
                except OSError:
                    pass
                return None
        return out_path
    if os.path.isfile(raw):
        return os.path.abspath(raw)
    return None


def _atomic_write_json(path: str, payload: Any, prefix: str = ".ap-export-") -> None:
    out_dir = os.path.dirname(os.path.abspath(path))
    os.makedirs(out_dir, exist_ok=True)
    fd, tmp_path = tempfile.mkstemp(dir=out_dir, prefix=prefix, suffix=".json")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(payload, f, separators=(",", ":"))
        os.replace(tmp_path, path)
    except Exception:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass
        raise


def _validate_url(url: str) -> bool:
    try:
        result = urlparse(url)
        return all([result.scheme, result.netloc])
    except Exception:
        return False


def _json_safe(val: Any) -> Any:
    if val is None or isinstance(val, (bool, int, float, str)):
        return val
    if isinstance(val, (set, frozenset)):
        return sorted((_json_safe(x) for x in val), key=lambda x: str(x))
    if isinstance(val, (list, tuple)):
        return [_json_safe(x) for x in val]
    if isinstance(val, dict):
        return {str(k): _json_safe(v) for k, v in val.items()}
    return str(val)


def _export_options_schema(ap_version: str) -> dict[str, Any]:
    try:
        from Options import (
            Choice,
            FreeText,
            NamedRange,
            Option,
            OptionCounter,
            OptionList,
            OptionSet,
            Range,
            TextChoice,
            Toggle,
            Visibility,
        )
        from worlds.AutoWorld import AutoWorldRegister
    except Exception:
        return {"ap_version": ap_version, "games": []}

    def option_can_be_randomized(opt_cls: type) -> bool:
        if not getattr(opt_cls, "supports_weighting", True):
            return False
        if issubclass(opt_cls, FreeText) and not issubclass(opt_cls, TextChoice):
            return False
        return True

    def serialize_option(name: str, opt_cls: type) -> dict[str, Any]:
        display_name = str(getattr(opt_cls, "display_name", name) or name)
        raw_doc = getattr(opt_cls, "__doc__", None)
        doc = textwrap.dedent(raw_doc).strip() if raw_doc else ""
        vis = getattr(opt_cls, "visibility", Visibility.all)
        can_rand = option_can_be_randomized(opt_cls)
        raw_default = getattr(opt_cls, "default", None)
        default_is_random = isinstance(raw_default, str) and raw_default == "random"

        base: dict[str, Any] = {
            "name": name,
            "display_name": display_name,
            "doc": doc,
            "visibility_simple_ui": bool(vis & Visibility.simple_ui),
            "visibility_complex_ui": bool(vis & Visibility.complex_ui),
            "visibility_template": bool(vis & Visibility.template),
            "can_randomize": can_rand,
            "default_is_random": default_is_random,
        }

        try:
            if issubclass(opt_cls, NamedRange):
                r_start = int(getattr(opt_cls, "range_start", 0))
                r_end = int(getattr(opt_cls, "range_end", 1))
                special = {
                    str(k): int(v)
                    for k, v in getattr(opt_cls, "special_range_names", {}).items()
                }
                if isinstance(raw_default, str):
                    if raw_default in special:
                        def_name: str | None = raw_default
                        def_int = special[raw_default]
                    elif raw_default.lower() in special:
                        def_name = raw_default.lower()
                        def_int = special[def_name]
                    else:
                        def_name = None
                        def_int = r_start
                else:
                    def_int = int(raw_default) if raw_default is not None else r_start
                    def_name = next((k for k, v in special.items() if v == def_int), None)
                base.update(
                    {
                        "kind": "named_range",
                        "range_start": r_start,
                        "range_end": r_end,
                        "special_range_names": special,
                        "default_int": def_int,
                        "default_name": def_name,
                    }
                )
            elif issubclass(opt_cls, Range):
                r_start = int(getattr(opt_cls, "range_start", 0))
                r_end = int(getattr(opt_cls, "range_end", 1))
                def_int = (
                    int(raw_default)
                    if isinstance(raw_default, int) and not isinstance(raw_default, bool)
                    else r_start
                )
                base.update(
                    {
                        "kind": "range",
                        "range_start": r_start,
                        "range_end": r_end,
                        "default": def_int,
                    }
                )
            elif issubclass(opt_cls, Toggle):
                def_bool = False if isinstance(raw_default, str) else bool(raw_default)
                base.update({"kind": "toggle", "default": def_bool})
            elif issubclass(opt_cls, TextChoice):
                name_lookup = getattr(opt_cls, "name_lookup", {})
                choices = [
                    {
                        "key": str(name_lookup[val]),
                        "label": str(opt_cls.get_option_name(val)),
                        "value": int(val),
                    }
                    for val in name_lookup
                ]
                if isinstance(raw_default, str):
                    def_str = "" if raw_default == "random" else raw_default
                elif raw_default in name_lookup:
                    def_str = str(name_lookup[raw_default])
                else:
                    def_str = str(raw_default) if raw_default is not None else ""
                base.update(
                    {
                        "kind": "text_choice",
                        "choices": choices,
                        "default": def_str,
                    }
                )
            elif issubclass(opt_cls, Choice):
                name_lookup = getattr(opt_cls, "name_lookup", {})
                choices = [
                    {
                        "key": str(name_lookup[val]),
                        "label": str(opt_cls.get_option_name(val)),
                        "value": int(val),
                    }
                    for val in name_lookup
                ]
                first_key = choices[0]["key"] if choices else ""
                if isinstance(raw_default, str):
                    def_str = first_key if raw_default == "random" else raw_default
                elif raw_default in name_lookup:
                    def_str = str(name_lookup[raw_default])
                else:
                    def_str = first_key
                base.update(
                    {
                        "kind": "choice",
                        "choices": choices,
                        "default": def_str,
                    }
                )
            elif issubclass(opt_cls, FreeText):
                base.update(
                    {
                        "kind": "free_text",
                        "default": "" if raw_default is None else str(raw_default),
                    }
                )
            elif issubclass(opt_cls, OptionSet):
                default_items = sorted(str(x) for x in (raw_default or ()))
                valid_keys = sorted(str(x) for x in (getattr(opt_cls, "valid_keys", None) or ()))
                base.update(
                    {
                        "kind": "option_set",
                        "default": default_items,
                        "valid_keys": valid_keys,
                        "verify_item_name": bool(getattr(opt_cls, "verify_item_name", False)),
                        "verify_location_name": bool(getattr(opt_cls, "verify_location_name", False)),
                        "convert_name_groups": bool(getattr(opt_cls, "convert_name_groups", False)),
                    }
                )
            elif issubclass(opt_cls, OptionList):
                raw_list = list(raw_default or ())
                if all(isinstance(x, (str, int, float, bool)) for x in raw_list):
                    default_items = [str(x) for x in raw_list]
                    valid_keys = sorted(
                        str(x) for x in (getattr(opt_cls, "valid_keys", None) or ())
                    )
                    base.update(
                        {
                            "kind": "option_list",
                            "default": default_items,
                            "valid_keys": valid_keys,
                            "verify_item_name": bool(getattr(opt_cls, "verify_item_name", False)),
                            "verify_location_name": bool(
                                getattr(opt_cls, "verify_location_name", False)
                            ),
                            "convert_name_groups": bool(
                                getattr(opt_cls, "convert_name_groups", False)
                            ),
                        }
                    )
                else:
                    base.update(
                        {
                            "kind": "unsupported",
                            "type_name": opt_cls.__name__,
                            "default_yaml": json.dumps(_json_safe(raw_list)),
                        }
                    )
            elif issubclass(opt_cls, OptionCounter):
                default_map = {str(k): int(v) for k, v in (raw_default or {}).items()}
                valid_keys = sorted(str(x) for x in (getattr(opt_cls, "valid_keys", None) or ()))
                min_v = getattr(opt_cls, "min", None)
                max_v = getattr(opt_cls, "max", None)
                base.update(
                    {
                        "kind": "option_counter",
                        "default": default_map,
                        "valid_keys": valid_keys,
                        "verify_item_name": bool(getattr(opt_cls, "verify_item_name", False)),
                        "verify_location_name": bool(getattr(opt_cls, "verify_location_name", False)),
                        "convert_name_groups": bool(getattr(opt_cls, "convert_name_groups", False)),
                        "min": int(min_v) if min_v is not None else None,
                        "max": int(max_v) if max_v is not None else None,
                    }
                )
            else:
                base.update(
                    {
                        "kind": "unsupported",
                        "type_name": opt_cls.__name__,
                        "default_yaml": json.dumps(_json_safe(raw_default)),
                    }
                )
        except Exception:
            base.update(
                {
                    "kind": "unsupported",
                    "type_name": opt_cls.__name__,
                    "default_yaml": json.dumps(_json_safe(raw_default)),
                }
            )
        return base

    games: list[dict[str, Any]] = []
    for world_name, cls in sorted(AutoWorldRegister.world_types.items(), key=lambda x: x[0]):
        if getattr(cls, "hidden", False):
            continue

        game = str(getattr(cls, "game", None) or world_name)
        wv = getattr(cls, "world_version", None)
        world_version: str | None = None
        if wv is not None:
            ver_str = wv.as_simple_string() if hasattr(wv, "as_simple_string") else str(wv)
            if ver_str and ver_str != "0.0.0":
                world_version = ver_str

        web = getattr(cls, "web", None)
        raw_page = getattr(web, "options_page", True) if web is not None else True
        if not raw_page:
            options_page: Any = "none"
        elif isinstance(raw_page, str):
            if _validate_url(raw_page):
                options_page = {"external_url": raw_page}
            else:
                candidate = "https://archipelago.gg/" + raw_page.lstrip("/")
                if _validate_url(candidate):
                    options_page = {"external_url": candidate}
                else:
                    options_page = "none"
        else:
            options_page = "built_in"

        items = sorted(str(k) for k in getattr(cls, "item_name_to_id", {}).keys())
        item_groups = sorted(str(k) for k in getattr(cls, "item_name_groups", {}).keys())
        locations = sorted(str(k) for k in getattr(cls, "location_name_to_id", {}).keys())
        location_groups = sorted(str(k) for k in getattr(cls, "location_name_groups", {}).keys())

        raw_presets = getattr(web, "options_presets", {}) if web is not None else {}
        presets: dict[str, dict[str, Any]] = {}
        if isinstance(raw_presets, dict):
            for preset_name, preset_vals in raw_presets.items():
                if isinstance(preset_vals, dict):
                    presets[str(preset_name)] = {
                        str(k): _json_safe(v) for k, v in preset_vals.items()
                    }

        web_groups = list(getattr(web, "option_groups", []) or []) if web is not None else []
        group_names = ["Game Options"]
        group_collapsed: dict[str, bool] = {"Game Options": False}
        for grp in web_groups:
            gname = str(grp.name)
            if gname not in group_names:
                group_names.append(gname)
            group_collapsed[gname] = bool(getattr(grp, "start_collapsed", False))

        grouped: dict[str, list[dict[str, Any]]] = {gname: [] for gname in group_names}
        options_dc = getattr(cls, "options_dataclass", None)
        type_hints = getattr(options_dc, "type_hints", {}) if options_dc is not None else {}

        for opt_name, opt_cls in type_hints.items():
            if not opt_name or not isinstance(opt_cls, type) or not issubclass(opt_cls, Option):
                continue
            vis = getattr(opt_cls, "visibility", Visibility.all)
            if not (vis & (Visibility.simple_ui | Visibility.complex_ui | Visibility.template)):
                continue
            target_group = next(
                (str(grp.name) for grp in web_groups if opt_cls in grp.options),
                "Game Options",
            )
            grouped[target_group].append(serialize_option(str(opt_name), opt_cls))

        groups = [
            {
                "name": gname,
                "start_collapsed": group_collapsed.get(gname, False),
                "options": opts,
            }
            for gname, opts in grouped.items()
            if opts
        ]

        games.append(
            {
                "game": game,
                "world_version": world_version,
                "options_page": options_page,
                "items": items,
                "item_groups": item_groups,
                "locations": locations,
                "location_groups": location_groups,
                "presets": presets,
                "groups": groups,
            }
        )

    return {"ap_version": ap_version, "games": games}


def export_index(*args: str) -> None:
    import Utils
    import worlds

    clean_args = [a for a in args if a != "--"]
    if len(clean_args) < 2:
        raise ValueError("Usage: export_index <out_json> <icons_dir> [options_schema_json]")
    out_json, icons_dir = clean_args[0], clean_args[1]
    options_schema_json = clean_args[2] if len(clean_args) >= 3 and clean_args[2] else None

    exported_components: list[dict[str, Any]] = []
    for comp in components:
        if comp.display_name == BRIDGE_COMPONENT_NAME:
            continue
        suffixes: list[str] = []
        has_custom_file_identifier = False
        if comp.file_identifier is not None:
            if isinstance(comp.file_identifier, SuffixIdentifier):
                suffixes = list(comp.file_identifier.suffixes)
            else:
                has_custom_file_identifier = True

        comp_type = comp.type.name if hasattr(comp.type, "name") else str(comp.type)
        icon_key = getattr(comp, "icon", "icon") or "icon"
        icon_path = _resolve_icon(icon_key, icons_dir)

        exported_components.append(
            {
                "display_name": comp.display_name,
                "description": getattr(comp, "description", "") or "",
                "component_type": comp_type,
                "script_name": getattr(comp, "script_name", None),
                "frozen_name": getattr(comp, "frozen_name", None),
                "cli": bool(getattr(comp, "cli", False)),
                "icon_key": icon_key,
                "icon_path": icon_path,
                "game_name": getattr(comp, "game_name", None),
                "supports_uri": bool(getattr(comp, "supports_uri", False)),
                "suffixes": suffixes,
                "has_custom_file_identifier": has_custom_file_identifier,
                "has_func": getattr(comp, "func", None) is not None,
            }
        )

    failed_loads = {
        str(k): str(v) for k, v in getattr(worlds, "failed_world_loads", {}).items()
    }
    ap_version = str(getattr(Utils, "__version__", "0.0.0"))

    payload = {
        "bridge_version": BRIDGE_VERSION,
        "version": ap_version,
        "local_path": os.path.abspath(Utils.local_path()),
        "user_path": os.path.abspath(Utils.user_path()),
        "indexed_at_unix": int(time.time()),
        "components": exported_components,
        "failed_world_loads": failed_loads,
    }

    _atomic_write_json(out_json, payload, prefix=".ap-index-")

    if options_schema_json:
        options_payload = _export_options_schema(ap_version)
        _atomic_write_json(options_schema_json, options_payload, prefix=".ap-options-")


if not any(c.display_name == BRIDGE_COMPONENT_NAME for c in components):
    components.append(
        Component(
            BRIDGE_COMPONENT_NAME,
            func=export_index,
            component_type=Type.HIDDEN,
            description="Internal metadata exporter for Archipelago Rune Launcher.",
        )
    )
