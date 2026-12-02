import argparse
import os
import re
import subprocess

import build_aux.build_common as bc
from build_aux.build_common import color

APP_IMAGE_DIR = "/tmp/SysDAppImage"
APP_DIR = f"{APP_IMAGE_DIR}/SysDManager.AppDir"
# APP_DIRLX = f"{APP_IMAGE_DIR}/LxSysDManager.AppDir"


def build_cargo():
    print(f"{color.CYAN}{color.BOLD}Compiling{color.END} ")

    bc.cmd_run(["cargo", "build", "--release", "--features", "appimage"])


def generating_translation_files():
    print(f"{color.CYAN}{color.BOLD}Generating translation files{color.END} ")

    bc.cmd_run(["cargo", "run", "-p", "transtools", "--", "packfiles"])


def linux_deploy():
    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")
    print(f"{color.CYAN}{color.BOLD}Use Linux deploy{color.END} ")

    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")
    # APP_DIR = APP_DIRLX

    # bc.cmd_run(["rm", "-vfr", APP_DIR])
    # bc.cmd_run(["mkdir", "-p", APP_DIR])

    # create_appdir(create_apprun=False)
    create_appdir(create_apprun=True)

    bc.cmd_run(
        [
            "linuxdeploy-x86_64.AppImage",
            "-v",
            "1",
            "--appdir",
            APP_DIR,
            "--executable=target/release/sysd-manager",
            # "--icon-filename=./data/icons/hicolor/scalable/apps/io.github.plrigaux.sysd-manager.svg",
            "--desktop-file",
            "./target/loc/io.github.plrigaux.sysd-manager.desktop",
            # "-l",
            # "/usr/lib/x86_64-linux-gnu/libharfbuzz.so.0",
            "-l",
            "/usr/lib/libharfbuzz.so.0",
            "-l",
            "/usr/lib/libfontconfig.so.1",
            # "-l",
            # "/usr/lib/libc.so",
            # "-l",
            # "/usr/lib/x86_64-linux-gnu/libfreetype.so.6"
            # "-l",
            # "/lib64/ld-linux-x86-64.so.2"
        ],
        on_fail_exit=False,
    )
    bc.cmd_run(["cp", "-v", "/lib/libc.so", f"{APP_DIR}/usr/lib"])

    print(f"{color.CYAN}{color.BOLD}Copy LD{color.END} ")

    copyld()

    # make_appimage()


def copyld():

    print(f"{color.CYAN}{color.BOLD}Copy LD{color.END} ")
    bc.cmd_run(["mkdir", "-p", f"{APP_DIR}/usr/lib64"])
    bc.cmd_run(["cp", "-v", "/lib64/ld-linux-x86-64.so.2", f"{APP_DIR}/usr/lib64"])


def create_appdir(create_apprun=True):
    print(f"{color.CYAN}{color.BOLD}Create AppDir{color.END} ")

    bc.cmd_run(["rm", "-fr", APP_DIR])
    bc.cmd_run(["mkdir", "-p", APP_DIR])
    # bc.cmd_run(["mkdir", "-p", f"{APP_DIR}/bin"])

    # bc.cmd_run(["cp", "target/release/sysd-manager", f"{APP_DIR}/bin"])

    bc.cmd_run(
        [
            "install",
            "-Dm755",
            "./target/release/sysd-manager",
            "-t",
            f"{APP_DIR}/usr/bin",
        ]
    )

    if create_apprun:
        bc.cmd_run(["ln", "-s", "./usr/bin/start", f"{APP_DIR}/AppRun"])

        bc.cmd_run(
            [
                "install",
                "-Dm755",
                "./packaging/appimage/start",
                "-t",
                f"{APP_DIR}/usr/bin",
            ]
        )

    bc.cmd_run(
        [
            "install",
            "-Dm644",
            "./data/icons/hicolor/scalable/apps/io.github.plrigaux.sysd-manager.svg",
            "-t",
            f"{APP_DIR}/usr/share/icons/hicolor/scalable/apps/",
        ]
    )

    PNG_256_DIR = f"{APP_DIR}/usr/share/icons/hicolor/256x256/apps"
    PNG_128_DIR = f"{APP_DIR}/usr/share/icons/hicolor/128x128/apps"
    PNG_64_DIR = f"{APP_DIR}/usr/share/icons/hicolor/64x64/apps"

    bc.cmd_run(
        [
            "ln",
            "-s",
            "-v",
            "./usr/share/icons/hicolor/scalable/apps/io.github.plrigaux.sysd-manager.svg",
            f"{APP_DIR}/io.github.plrigaux.sysd-manager.svg",
        ]
    )

    bc.cmd_run(
        [
            "mkdir",
            "-p",
            PNG_256_DIR,
        ]
    )

    bc.cmd_run(
        [
            "convert",
            "-resize",
            "256x256",
            "./data/icons/hicolor/scalable/apps/io.github.plrigaux.sysd-manager.svg",
            f"{PNG_256_DIR}/io.github.plrigaux.sysd-manager.png",
        ]
    )

    bc.cmd_run(
        [
            "mkdir",
            "-p",
            PNG_128_DIR,
        ]
    )

    bc.cmd_run(
        [
            "convert",
            "-resize",
            "128x128",
            "./data/icons/hicolor/scalable/apps/io.github.plrigaux.sysd-manager.svg",
            f"{PNG_128_DIR}/io.github.plrigaux.sysd-manager.png",
        ]
    )

    bc.cmd_run(
        [
            "mkdir",
            "-p",
            PNG_64_DIR,
        ]
    )

    bc.cmd_run(
        [
            "convert",
            "-resize",
            "64x64",
            "./data/icons/hicolor/scalable/apps/io.github.plrigaux.sysd-manager.svg",
            f"{PNG_64_DIR}/io.github.plrigaux.sysd-manager.png",
        ]
    )

    bc.cmd_run(
        [
            "ln",
            "-s",
            "-v",
            "./usr/share/icons/hicolor/256x256/apps/io.github.plrigaux.sysd-manager.png",
            f"{APP_DIR}/.DirIcon",
        ]
    )

    bc.cmd_run(
        [
            "install",
            "-Dm644",
            "./data/schemas/io.github.plrigaux.sysd-manager.gschema.xml",
            "-t",
            f"{APP_DIR}/usr/share/glib-2.0/schemas",
        ]
    )

    bc.cmd_run(
        [
            "install",
            "-Dm644",
            "./target/loc/io.github.plrigaux.sysd-manager.desktop",
            "-t",
            f"{APP_DIR}/usr/share/applications",
        ]
    )

    bc.cmd_run(
        [
            "ln",
            "-s",
            "-v",
            "usr/share/applications/io.github.plrigaux.sysd-manager.desktop",
            f"{APP_DIR}/io.github.plrigaux.sysd-manager.desktop",
        ]
    )
    # bc.cmd_run(
    #     [
    #         "install",
    #         "-Dm644",
    #         "./target/loc/io.github.plrigaux.sysd-manager.metainfo.xml",
    #         "-T",
    #         f"{APP_DIR}/usr/share/metainfo/io.github.plrigaux.sysd-manager.appdata.xml",
    #     ]
    # )
    bc.cmd_run(
        [
            "install",
            "-Dm644",
            "./target/loc/io.github.plrigaux.sysd-manager.metainfo.xml",
            "-t",
            f"{APP_DIR}/usr/share/metainfo",
        ]
    )

    bc.cmd_run(
        [
            "install",
            "-Dm644",
            "./data/metainfo/io.github.plrigaux.sysd-manager.releases.xml",
            "-T",
            f"{APP_DIR}/usr/share/metainfo/releases/io.github.plrigaux.sysd-manager.releases.xml",
        ]
    )

    bc.cmd_run(["cp", "-r", "./target/locale", f"{APP_DIR}/usr/share/"])

    print(f"{color.CYAN}{color.BOLD}Compile schemas{color.END} ")
    bc.cmd_run(["glib-compile-schemas", f"{APP_DIR}/usr/share/glib-2.0/schemas"])


def app_image_file_name(version=None) -> str:
    if version is None:
        version = bc.get_version()
    file_name = f"SysDManager-{version}-x86_64.AppImage"
    return file_name


def make_appimage():

    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")
    print(f"{color.GREEN}{color.BOLD}Make AppImage{color.END}")
    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")

    version = bc.get_version_cargo()

    my_env = os.environ.copy()
    my_env["ARCH"] = "x86_64"
    my_env["VERSION"] = version

    app_file_name = app_image_file_name(version)

    bc.cmd_run(
        [
            "appimagetool-x86_64.AppImage",
            "--updateinformation",
            "gh-releases-zsync|plrigaux|sysd-manager|latest|SysDManager-*-x86_64*.AppImage.zsync",
            APP_DIR,
            f"{APP_IMAGE_DIR}/{app_file_name}",
        ],
        env=my_env,
    )

    # To clean the working space
    bc.cmd_run(
        [
            "mv",
            f"{app_file_name}.zsync",
            APP_IMAGE_DIR,
        ],
        env=my_env,
    )


def pack_libs():
    print(f"{color.CYAN}{color.BOLD}Parse libs{color.END} ")

    """     os.chdir("..")

        curdir = os.getcwd()
        print(f"{color.BLUE}{color.BOLD}current working dir:{color.END} ", curdir) 
    """

    output = subprocess.check_output(["ldd", "target/release/sysd-manager"])
    result = {}

    output = output.decode("utf-8")

    valid = re.compile(r"([\S]+) => (\S+)")

    for i, row in enumerate(output.split("\n")):
        m = valid.search(row)
        print(i)

        print(row, m)
        if m:
            result[m[1]] = m[2]

    # print(result)

    # WARNING: Blacklisted file ld-linux-x86-64.so.2 found
    # WARNING: Blacklisted file libm.so.6 found
    # WARNING: Blacklisted file libz.so.1 found
    # WARNING: Blacklisted file libfribidi.so.0 found
    exclude = {
        # "libc",
        # "libicudata",
        # "libstdc++",
        # because essential on the disto
        # "libsystemd",
        # Blacklisted
        "ld-linux-x86-64",
        "/lib64/ld-linux-x86-64",
        # "libm",
        # "libresolv",
        # "libEGL",
        # "libGLdispatch",
        # "libGLX",
        # "libdrm",
        # "libgbm",
        # "libxcb",
        # "libX11",
        # "libX11-xcb",
        # "libwayland-client",
        # "libfontconfig",
        # "libfreetype",
        # "libharfbuzz",
        # "libcom_err",
        # "libexpat",
        # "libgcc_s",
        # "libz",
        # "libfribidi",
        # "libgmp",
    }

    for key, value in result.items():
        lib_name = key.split(".", 1)[0]
        # print(lib_name)
        if lib_name in exclude:
            print(f"{color.YELLOW}Excludes lib {lib_name}{color.END}")
        else:
            print(f"{lib_name} -- {key}")
            bc.cmd_run(["install", "-Dm755", value, "-t", f"{APP_DIR}/usr/lib"])

    copyld()


def build():
    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")
    print(f"{color.GREEN}{color.BOLD}Creating an AppImage{color.END}")
    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")

    build_cargo()

    generating_translation_files()

    # linux_deploy()

    create_appdir()

    pack_libs()


def linux_build():
    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")
    print(f"{color.GREEN}{color.BOLD}Creating an AppImage{color.END}")
    print(f"{color.GREEN}{color.BOLD}--------------------{color.END}")

    build_cargo()

    generating_translation_files()

    linux_deploy()

    # create_appdir()

    # pack_libs()

    make_appimage()


def just_publish():
    version = bc.get_version_cargo()
    print(f"{color.CYAN}Publishing version {color.BOLD}{version}{color.END}")

    file = f"{APP_IMAGE_DIR}/{app_image_file_name(version)}"

    bc.release_upload_file(file)

    file = f"{APP_IMAGE_DIR}/{app_image_file_name(version)}.zsync"

    bc.release_upload_file(file)


def publish_upload():
    version = bc.get_version()

    file = app_image_file_name(version)

    bc.release_upload_file(f"{APP_IMAGE_DIR}/{file}")


def publish():
    build()
    make_appimage()
    just_publish()


def main():

    parser = argparse.ArgumentParser(
        description="Appimage builder",
        formatter_class=argparse.ArgumentDefaultsHelpFormatter,
    )

    parser.add_argument(
        "action",
        choices=["build", "publish", "linux", "structure", "pack", "upload", "release"],
        help="action to perform",
    )

    args = parser.parse_args()

    bc.position_on_root()

    curdir = os.getcwd()
    print(f"{color.BLUE}{color.BOLD}current working dir:{color.END} ", curdir)

    match args.action:
        case "structure":
            build()
        case "build":
            build()
            make_appimage()
        case "publish":
            publish()
        case "release":
            just_publish()
        case "linux":
            linux_build()
        case "pack":
            make_appimage()
        case "upload":
            publish_upload()
