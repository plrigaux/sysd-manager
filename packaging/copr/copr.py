import argparse
import csv
import glob
import os
import pathlib
import re
import sys

import build_aux.build_common as bc
from build_aux.build_common import color

G_RPM_VERSION = None
G_SRPM_PATH = None
G_MOCK_SRPM_ROOT = None
G_MOCK_RPM_ROOT = None
SPEC_FILE_PATH = None
G_LOCAL_RPM_DIR = "/tmp/copr"
G_SOURCES_DIR = f"{G_LOCAL_RPM_DIR}/SOURCES"
G_SPECS_DIR = f"{G_LOCAL_RPM_DIR}/SPECS"
COPR_REPO = "sysd-manager"
ARCH = "N/A"


def main():

    bc.position_on_root()

    parser = argparse.ArgumentParser(
        description="Copr RPM builder",
        formatter_class=argparse.ArgumentDefaultsHelpFormatter,
    )

    parser.add_argument(
        "action",
        help="ction to perform",
        default="mock",
        choices=["mock", "spec", "srpm", "copr", "clean"],
    )

    parser.add_argument(
        "-d",
        "--allow_dirty",
        action="store_true",
        dest="allow_dirty",
        help="allow not commited file",
        default=False,
    )

    parser.add_argument(
        "-a", "--arch", dest="architecture", help="build architecture", default="x86_64"
    )

    parser.add_argument(
        "-o",
        "--only",
        dest="only",
        action="store_true",
        help="only use build mode",
        default=False,
    )

    args = parser.parse_args()

    global ARCH
    ARCH = args.architecture

    print(
        f"{color.BOLD}Build for {color.CYAN}Copr{color.END} architecture {color.CYAN}{
            ARCH
        }{color.END}"
    )

    match args.action:
        case "spec":
            init(args)
            build_spec()
        case "srpm":
            init(args)
            if not args.only:
                build_spec()
            buildSRPM()
        case "mock":
            init(args)
            if not args.only:
                build_spec()
                buildSRPM()
            mock()
        case "copr":
            init(args)
            if not args.only:
                build_spec()
                buildSRPM()
            copr()
        case "clean":
            clean()


def build_spec():
    print(f"{color.CYAN}{color.BOLD}Info:{color.END} make source")

    bc.cmd_run(
        [
            "git",
            "archive",
            "--format=tar",
            f"--prefix=sysd-manager-{G_RPM_VERSION}/",
            f"--output={G_SOURCES_DIR}/sysd-manager-{G_RPM_VERSION}.crate",
            "HEAD",
        ]
    )

    print(f"{color.CYAN}{color.BOLD}Info:{color.END} make specfile")

    global SPEC_FILE_PATH
    SPEC_FILE_PATH = f"{G_SPECS_DIR}/rust-sysd-manager.spec"

    print(f"{color.CYAN}{color.BOLD}Info:{color.END} replace FIXME licence")

    file_path = "./packaging/copr/rust-sysd-manager.spec"
    case_insensitive_search_and_replace(
        file_path, SPEC_FILE_PATH, r"Version:.*", f"Version:        {G_RPM_VERSION}"
    )


def case_insensitive_search_and_replace(
    file_path, file_path_out, search_word, replace_word
):
    with open(file_path, "r") as file:
        pattern = re.compile(search_word)
        file_contents = file.read()
        updated_contents = pattern.sub(replace_word, file_contents)

    with open(file_path_out, "w") as file:
        print(
            f"{color.CYAN}{color.BOLD}Info:{color.END} write transfoermed file from '{file_path}' to '{file_path_out}'"
        )
        file.write(updated_contents)


def init(args):
    if bc.is_repo_dirty():
        print("git repo dirty")
        if args.allow_dirty:
            print("Bypass dity")
        else:
            sys.exit()

    global VERSION_ID
    global G_MOCK_SRPM_ROOT
    global G_MOCK_RPM_ROOT
    global G_RPM_VERSION

    VERSION_ID = bc.get_version_cargo()

    G_RPM_VERSION = VERSION_ID
    # VERSION_ID="rawhide"
    # use host's arch for srpm
    G_MOCK_SRPM_ROOT = f"fedora-{VERSION_ID}-{ARCH}"
    # use user's arch for rpm
    G_MOCK_RPM_ROOT = f"fedora-{VERSION_ID}-{ARCH}"

    clean()
    bc.cmd_run(["mkdir", "-p", f"{G_LOCAL_RPM_DIR}/SPECS"])
    bc.cmd_run(["mkdir", "-p", G_SOURCES_DIR])

    os.environ["RPM_VERSION"] = G_RPM_VERSION
    print("cargo version", G_RPM_VERSION)


def clean():
    bc.cmd_run(["rm", "-rf", G_LOCAL_RPM_DIR])
    # clean_gschema()


def buildSRPM():
    print(f"{color.CYAN}{color.BOLD}Info:{color.END} build SRPM")

    bc.cmd_run(["tree", G_LOCAL_RPM_DIR])

    bc.cmd_run(
        [
            "mock",
            "--buildsrpm",
            "--root",
            G_MOCK_SRPM_ROOT,
            "--spec",
            SPEC_FILE_PATH,
            "--sources",
            G_SOURCES_DIR,
        ]
    )

    print(f"{color.CYAN}{color.BOLD}Info:{color.END} copy SRPM to '{G_LOCAL_RPM_DIR}'")
    bc.cmd_run(["ls", "-l", f"/var/lib/mock/{G_MOCK_SRPM_ROOT}/result"])

    bc.cmd_run(
        [
            f"cp -v /var/lib/mock/{G_MOCK_SRPM_ROOT}/result/rust-sysd-manager-*.src.rpm {G_LOCAL_RPM_DIR}"
        ],
        shell=True,
    )

    set_srpm_path()


def set_srpm_path():
    global G_SRPM_PATH
    path = f"tmp/rust-sysd-manager-{G_RPM_VERSION}-*.src.rpm"
    for filename in glob.glob(path):
        G_SRPM_PATH = filename

    print(f"{color.CYAN}{color.BOLD}SRPM path:{color.END} {G_SRPM_PATH}")


def mock():
    print(
        f"{color.BOLD}{color.CYAN}Info:${color.END} Build localy RPM (mock) for ${
            color.BOLD
        } {ARCH}{color.END}"
    )

    bc.cmd_run(
        [
            "mock",
            "--rebuild",
            "--root",
            G_MOCK_SRPM_ROOT,
            "--spec",
            SPEC_FILE_PATH,
            G_SRPM_PATH,
        ]
    )

    location = f"/var/lib/mock/{G_MOCK_RPM_ROOT}/result"
    print(f"{color.BOLD}{color.CYAN}Info:{color.END} Build result on '{location}'")
    bc.cmd_run(["ls", "-l", location])

    bc.cmd_run(
        [
            f"cp -v /var/lib/mock/{G_MOCK_RPM_ROOT}/result/sysd-manager-{G_RPM_VERSION}*{ARCH}.rpm {G_LOCAL_RPM_DIR}"
        ],
        shell=True,
    )


def copr():
    print(
        f"{color.BOLD}{color.CYAN}Info:{color.END} copr build {color.BOLD}{COPR_REPO}{
            color.END
        } of {color.BOLD}{G_SRPM_PATH}{color.END} for {color.BOLD}{ARCH}{color.END}"
    )

    bc.cmd_run(["copr-cli", "build", "-r", G_MOCK_RPM_ROOT, COPR_REPO, G_SRPM_PATH])


main()
