"""scripts/release.sh: the tag of a version (app-X.Y.Z, fw-X.Y.Z) pushed to a remote, and its refusals. In throw-away
git repositories with a bare one as the remote. Nothing is built and nothing touches a device or the network."""
import os
import shutil
import subprocess

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "..", "..", "scripts", "release.sh")


def git(repo, *args):
    env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t",
               GIT_COMMITTER_EMAIL="t@example.invalid", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull)
    return subprocess.run(["git", "-C", str(repo)] + list(args), check=True, capture_output=True, text=True,
                          env=env).stdout.strip()


def write(repo, rel, text):
    path = os.path.join(str(repo), rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


class World:
    """A checkout with the files release.sh reads, pushed to a bare remote `origin`."""

    def __init__(self, tmp, app="0.1.0", fw="0.4.0", pkg=None, crate=None, store=True):
        self.remote = tmp / "remote.git"
        self.repo = tmp / "repo"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(self.remote)], check=True)
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.repo)], check=True)
        os.makedirs(self.repo / "scripts")
        shutil.copy(SCRIPT, self.repo / "scripts" / "release.sh")
        write(self.repo, "host/ui/src-tauri/tauri.conf.json",
              '{\n  "productName": "MASS80 Manager",\n  "version": "%s",\n  "identifier": "x"\n}\n' % app)
        write(self.repo, "host/ui/package.json", '{\n  "name": "ui",\n  "version": "%s"\n}\n' % (pkg or app))
        write(self.repo, "host/ui/src-tauri/Cargo.toml",
              '[package]\nname = "m80-ui"\nversion = "%s"\n\n[dependencies]\ntauri = { version = "2" }\n'
              % (crate or app))
        write(self.repo, "firmware/CMakeLists.txt", 'project(m80fw)\nset(PROJECT_VER "%s")\n' % fw)
        if store:
            write(self.repo, "releases/firmware/%s/m80fw.bin" % fw, "image")
            write(self.repo, "releases/firmware/%s/m80fw.bin.json" % fw, "{}")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "first")
        git(self.repo, "remote", "add", "origin", str(self.remote))
        git(self.repo, "push", "-q", "origin", "main")
        self.commit = git(self.repo, "rev-parse", "HEAD")

    def run(self, *args):
        env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull)
        p = subprocess.run(["sh", str(self.repo / "scripts" / "release.sh")] + list(args), capture_output=True,
                           text=True, env=env)
        return p.returncode, p.stdout + p.stderr

    def remote_tags(self):
        return dict(line.split()[::-1] for line in git(self.remote, "show-ref", "--tags").splitlines()) \
            if subprocess.run(["git", "-C", str(self.remote), "show-ref", "--tags", "-q"]).returncode == 0 else {}

    def refused(self, *args):
        rc, out = self.run(*args)
        assert rc == 1, out
        assert self.remote_tags() == {}
        return out


def test_app_tag_is_pushed_and_not_kept_locally(tmp_path):
    w = World(tmp_path)
    rc, out = w.run("app")
    assert rc == 0, out
    assert w.remote_tags() == {"refs/tags/app-0.1.0": w.commit}
    assert "pushed the tag app-0.1.0 (MASS80 Manager 0.1.0)" in out and "draft release" in out
    assert git(w.repo, "tag", "-l") == ""


def test_fw_tag_is_pushed(tmp_path):
    w = World(tmp_path)
    rc, out = w.run("fw")
    assert rc == 0, out
    assert w.remote_tags() == {"refs/tags/fw-0.4.0": w.commit}
    assert "fw-0.4.0 (m80fw 0.4.0)" in out


def test_both_tags_live_side_by_side(tmp_path):
    w = World(tmp_path)
    assert w.run("app")[0] == 0 and w.run("fw")[0] == 0
    assert set(w.remote_tags()) == {"refs/tags/app-0.1.0", "refs/tags/fw-0.4.0"}


def test_dry_run_pushes_nothing(tmp_path):
    w = World(tmp_path)
    rc, out = w.run("fw", "--dry-run")
    assert rc == 0 and "would push the tag fw-0.4.0" in out
    assert w.remote_tags() == {}


def test_commit_option_tags_that_commit_and_reads_its_versions(tmp_path):
    w = World(tmp_path)
    first = w.commit
    write(w.repo, "host/ui/src-tauri/tauri.conf.json", '{\n  "version": "0.2.0"\n}\n')
    write(w.repo, "host/ui/package.json", '{\n  "version": "0.2.0"\n}\n')
    write(w.repo, "host/ui/src-tauri/Cargo.toml", '[package]\nversion = "0.2.0"\n')
    git(w.repo, "commit", "-q", "-am", "0.2.0")
    git(w.repo, "push", "-q", "origin", "main")
    rc, out = w.run("app", "--commit", first)
    assert rc == 0, out
    assert w.remote_tags() == {"refs/tags/app-0.1.0": first}


def test_an_existing_tag_is_refused(tmp_path):
    w = World(tmp_path)
    assert w.run("app")[0] == 0
    rc, out = w.run("app")
    assert rc == 1 and "the tag app-0.1.0 exists on 'origin'" in out and "raise the version" in out


def test_a_local_tag_of_the_same_name_is_left_alone(tmp_path):
    w = World(tmp_path)
    git(w.repo, "commit", "-q", "--allow-empty", "-m", "other")
    git(w.repo, "push", "-q", "origin", "main")
    git(w.repo, "tag", "fw-0.4.0", w.commit)
    rc, out = w.run("fw")
    assert rc == 0, out
    assert w.remote_tags() == {"refs/tags/fw-0.4.0": git(w.repo, "rev-parse", "HEAD")}
    assert git(w.repo, "rev-parse", "fw-0.4.0") == w.commit


def test_changes_in_the_checkout_are_refused(tmp_path):
    w = World(tmp_path)
    write(w.repo, "note.txt", "x")
    assert "the checkout has changes" in w.refused("app")


def test_a_commit_that_is_not_on_the_remotes_main_is_refused(tmp_path):
    w = World(tmp_path)
    git(w.repo, "commit", "-q", "--allow-empty", "-m", "local only")
    assert "is not on origin's main: push it first" in w.refused("app")


def test_versions_that_disagree_are_refused(tmp_path):
    assert "host/ui/package.json says 0.0.9, tauri.conf.json says 0.1.0" in World(tmp_path / "a", pkg="0.0.9").refused(
        "app")
    assert "Cargo.toml says 0.0.9" in World(tmp_path / "b", crate="0.0.9").refused("app")


def test_fw_needs_its_release_in_the_store(tmp_path):
    w = World(tmp_path, store=False)
    assert "releases/firmware/0.4.0/m80fw.bin is not committed" in w.refused("fw")
    assert w.run("app", "--dry-run")[0] == 0  # the app tag does not need it


def test_a_version_that_is_not_x_y_z_is_refused(tmp_path):
    assert "'next' is not a version X.Y.Z" in World(tmp_path, app="next").refused("app")


@pytest.mark.parametrize("args", [(), ("both",), ("app", "fw"), ("app", "--remote"), ("app", "--push")])
def test_usage(tmp_path, args):
    w = World(tmp_path)
    rc, out = w.run(*args)
    assert rc == 2 and "scripts/release.sh app|fw" in out
    assert w.remote_tags() == {}


def test_an_unknown_remote_or_commit_is_refused(tmp_path):
    w = World(tmp_path)
    assert "no remote 'nowhere'" in w.refused("app", "--remote", "nowhere")
    assert "no commit 'nope'" in w.refused("app", "--commit", "nope")
