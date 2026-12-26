# Live seed inputs: the folders and files that the screen calls of a live run name, made new before the studio starts.
#
# WHY IT EXISTS (sprint 28l, C4 fix round F1l). 15 screen calls carry `inputs` that must exist before a live run: a scan
# project, a demo workspace file, plans and data folders, and a studio project record that names the demo project. Both
# build/live-screens-compare.sh and build/live-serve.sh call this script before the studio starts and reads its store.
#
# Usage:  bash build/live-seed-inputs.sh <inputs folder> <studio config folder>
# Exit:   0 when the inputs are made and the studio project record is written; 2 when refused (wrong number of arguments,
#         an inputs folder not starting with /tmp/c4-, or a studio config folder not starting with /tmp/). A refused run
#         creates nothing.
# Output: one line on success: seeded <inputs folder> and <studio config folder>/projects.json
set -uo pipefail

usage() {
    echo "usage: bash build/live-seed-inputs.sh <inputs folder> <studio config folder>" >&2
}

if [ "$#" -ne 2 ]; then
    usage
    exit 2
fi

INPUTS="$1"
CONFIG="$2"

case "$INPUTS" in
    /tmp/c4-*) ;;
    *) echo "refused: the inputs folder must start with /tmp/c4-: $INPUTS" >&2; exit 2 ;;
esac

case "$CONFIG" in
    /tmp/*) ;;
    *) echo "refused: the studio config folder must start with /tmp/: $CONFIG" >&2; exit 2 ;;
esac

# Make the inputs folder new, so that no file of an earlier run is left.
rm -rf "$INPUTS"
mkdir -p "$INPUTS/scan/alpha/src/main/java/c4" "$INPUTS/plans" "$INPUTS/data" "$INPUTS/c4-demo-project" || {
    echo "could not make the inputs folder: $INPUTS" >&2
    exit 2
}

cat > "$INPUTS/scan/alpha/pom.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>c4</groupId>
  <artifactId>alpha</artifactId>
  <version>1</version>
</project>
EOF

cat > "$INPUTS/scan/alpha/src/main/java/c4/Alpha.java" <<'EOF'
package c4;

public class Alpha {
}
EOF

printf '{\n  "folders": [\n    { "path": "%s/scan/alpha" }\n  ]\n}\n' "$INPUTS" > "$INPUTS/demo.code-workspace"

# The studio's project store: one project record, no workspaces, in the studio config folder of the scratch HOME.
mkdir -p "$CONFIG" || {
    echo "could not make the studio config folder: $CONFIG" >&2
    exit 2
}

printf '{\n  "version": 1,\n  "workspaces": [],\n  "projects": [\n    {\n      "id": "c4-demo-project",\n      "name": "c4-demo-project",\n      "projectPath": "%s/c4-demo-project",\n      "workspaceName": "c4-workspace",\n      "assignedPort": 0\n    }\n  ]\n}\n' "$INPUTS" > "$CONFIG/projects.json"

echo "seeded $INPUTS and $CONFIG/projects.json"
exit 0
