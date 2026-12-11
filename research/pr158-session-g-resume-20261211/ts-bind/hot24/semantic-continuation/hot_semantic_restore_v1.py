"""Restore only explicitly closed original metadata; never replay a data gate.

The caller pins the complete first and supplemental reports before calling
these pure helpers. No archive, source, ELF, metric or KV payload is read here.
"""
import copy


BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
SOURCE_ROLES = {
    "baseline": {"server", "native-driver", "commands-driver", "wire-driver", "network-driver"},
    "candidate": {"server", "native-driver", "commands-driver"},
}


def completion(commands, folder, check):
    row = commands["original_commands"].get(folder)
    check(isinstance(row, dict) and row.get("started") is True and row.get("finished") is True
          and isinstance(row.get("launch"), dict) and isinstance(row.get("completion"), dict),
          "restored process has an already-bound original launch/completion: " + folder)
    return row["completion"]


def restore_source_commands(source, commands, check):
    """Reconstruct precisely the command calls made by the closed source methods.

    Unknown build children are deliberately not added. The unchanged final
    command-roster gate will still see and reject them as unclassified.
    """
    check(source["complete"] is True and source["unknown"] == []
          and source["actual_elf_aliases"] == 8 and source["actual_elf_bodies"] == 7,
          "only the completed eight-alias source proof can be inherited")
    expected_aliases = {arm + "/" + role for arm, roles in SOURCE_ROLES.items() for role in roles}
    check(set(source["aliases"]) == expected_aliases and set(source["builds"]) == set(SOURCE_ROLES),
          "exact closed source alias and arm roster")
    keys = {"source-preflight-command"}
    for arm, roles in SOURCE_ROLES.items():
        build = source["builds"][arm]
        check(build["complete"] is True and set(build["aliases"]) == roles
              and build["sha"] == (BASE if arm == "baseline" else CANDIDATE),
              "exact completed inherited source arm: " + arm)
        keys.add("commands/build-" + arm)
        keys.update("builds/" + arm + "/" + name
                    for name in ("checkout", "original-manifest-check", "cargo-build", "move-source"))
        for role in roles:
            alias = source["aliases"][arm + "/" + role]
            check(alias["source_arm"] == arm and alias["role"] == role,
                  "closed original source alias role")
            if role != "server":
                folder = "builds/" + arm + "/build-" + role
                check(alias["actual_command"] == source["output_root"] + "/" + folder + "/command.json",
                      "closed driver alias names its exact original command")
                keys.add(folder)
    check(len(keys) == 17, "exact seventeen closed source command calls")
    restored = {folder: completion(commands, folder, check) for folder in sorted(keys)}
    excluded = sorted(folder for folder in commands["original_commands"]
                      if folder.startswith("builds/") and folder not in keys)
    return restored, dict(restored_commands=len(restored), exact_keys=sorted(restored),
                          excluded_build_namespace_commands=excluded,
                          scope="restore exact already-verified method-call roster; no prefix classification or source rerun")


def kv_children(folder, cell, arm, check):
    check(cell["facet"] == "idle-kv" and cell["surface"] in ("commands", "tcp")
          and cell["mode"] in ("memory", "write", "sync") and cell["workload"] in ("kv-get", "kv-set"),
          "only frozen ordinary KV observations may be inherited")
    tcp = cell["surface"] == "tcp"
    selected = "baseline" if tcp else arm
    driver = "wire-driver" if tcp else "commands-driver"
    children = {folder + "/measurement": (selected, driver)}
    timed = {"client" if tcp else "embedded": folder + "/measurement"}
    if tcp:
        children[folder + "/server-initial"] = (arm, "server")
        timed["service"] = folder + "/server-initial"
    if cell["mode"] != "memory":
        children[folder + "/reopen-driver"] = (selected, driver)
        if tcp:
            children[folder + "/server-reopen"] = (arm, "server")
    return children, timed


def restore_kv_metadata(prior, metrics, plan, commands, member_identity, check):
    """Use completed KV semantics plus exact original command dictionaries.

    Returned process values are the original completion dictionaries used by
    Functional.launch. Their timing is subsequently checked by the unchanged
    global schedule, which did not complete in the prior attempt.
    """
    source = prior["source"]
    previous = {}
    for row in prior["functional"]["observations"]:
        check(row["directory"] not in previous, "unique prior functional observation")
        previous[row["directory"]] = row
    patches = {}
    for row in prior["gate_overlay"]["observation_gate_patches"]:
        check(row["directory"] not in patches, "unique prior proof patch")
        patches[row["directory"]] = row
    expected = []
    for i, cell in enumerate(plan["cells_in_order"]):
        if cell["facet"] != "idle-kv":
            continue
        for phase in ("aa", "ab"):
            stage = metrics["cells"][i]["stages"][phase]
            check(stage["present"] is True, "all inherited ordinary KV stages were actually executed")
            for numeric in stage["observations"]:
                check(numeric["present"] is True, "no absent observation may be restored as completed KV")
                expected.append((cell, numeric, plan[phase + "_roles"][numeric["role"]]))
    check(len(expected) == 288 and len({x[1]["directory"] for x in expected}) == 288,
          "exact 288 inherited ordinary KV observations")
    processes, refs, observed, associations = {}, {}, [], []
    expected_folders = {row["directory"] for _, row, _ in expected}
    for cell, numeric, arm in expected:
        folder = numeric["directory"]
        old, patch = previous.get(folder), patches.get(folder)
        check(isinstance(old, dict) and old.get("complete") is True and old.get("functional") is True
              and old.get("source_arm") == arm,
              "original completed KV semantic gate is required before metadata restoration")
        check(isinstance(patch, dict) and patch.get("independent_functional_gate") is True
              and patch.get("source_gate") is True and patch.get("unknown") is None,
              "original completed KV outer proof patch is required")
        children, timed = kv_children(folder, cell, arm, check)
        for directory, (source_arm, role) in children.items():
            value = completion(commands, directory, check)
            check(value["binary"] == source["aliases"][source_arm + "/" + role],
                  "restored actual KV process is the exact original source alias")
            check(directory not in processes, "unique restored KV child process")
            processes[directory] = value
        old_roles = patch["actual_process_elfs"]
        check(isinstance(old_roles, dict) and set(old_roles) == set(timed),
              "all and only actual inherited timed KV roles")
        for role, directory in timed.items():
            proof, value = old_roles[role], processes[directory]
            alias = value["binary"]
            original_member = member_identity(directory + "/completion.json")
            check(proof["verified"] is True and proof["pid"] == value["pid"]
                  and proof["process_directory"] == directory
                  and proof["completion_member"] == directory + "/completion.json"
                  and proof["sha256"] == alias["sha256"] and proof["bytes"] == alias["bytes"]
                  and proof["completion_sha256"] == original_member["sha256"],
                  "prior timed PID/ELF/completion tuple matches restored original KV process")
            associations.append(dict(directory=directory, role=role, pid=value["pid"],
                                     completion_sha256=proof["completion_sha256"],
                                     sha256=proof["sha256"], bytes=proof["bytes"]))
        measured = processes[folder + "/measurement"]["binary"]
        check(patch["elf_identity"] == {key: measured[key] for key in ("source_arm", "role", "sha256", "bytes")},
              "inherited KV driver identity is the actual original measured driver")
        refs[folder] = dict(source_arm=arm, independent_functional_gate=True, source_gate=True,
                            elf_identity=copy.deepcopy(patch["elf_identity"]),
                            verified_process_elfs=copy.deepcopy(old_roles))
        observed.append(copy.deepcopy(old))
    completed = {folder for folder, row in previous.items() if row.get("complete") is True}
    check(completed == expected_folders,
          "no additional or unproven semantic observation is inherited")
    extra = sorted(folder for folder in commands["original_commands"]
                   if "/".join(folder.split("/")[:4]) in expected_folders and folder not in processes)
    return dict(processes=processes, references=refs, observations=observed,
                receipt=dict(observations=288, process_count=len(processes),
                             exact_process_keys=sorted(processes), timed_process_associations=associations,
                             excluded_KV_namespace_commands=extra,
                             timing_scope="original completion values restored; global timing remains a new gate",
                             semantic_KV_payloads_reread=False, source_ELF_reverified=False))
