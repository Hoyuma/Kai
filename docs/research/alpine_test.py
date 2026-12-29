"""Reproduce failure cases using a disposable record, without a Blender or UE process."""
import json
import tempfile
import unittest
from pathlib import Path

import alpine as a
import alpine_finish as finish


class Safety(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = a.ROOT
        a.ROOT = Path(self.tmp.name)
        self.addCleanup(setattr,a,"ROOT",self.root)
        self.folder = a.ROOT/"Probe"
        self.folder.mkdir()

    def test_receipt_and_repair(self):
        src = self.root/"North"
        receipt = self.folder/"13-0000.json"
        row = a.read(src/receipt.name)
        plan = a.read(src/"plan.json")
        for p in [receipt.name,"plan.json",row["file"]]:
            a.shutil.copyfile(src/p,self.folder/p)
        image = a.check_frame(receipt,plan)
        with self.assertRaises(ValueError):
            a.invalidate("repair:Probe:13-0000")
        image.write_bytes(image.read_bytes()[:80])
        with self.assertRaises(ValueError):
            a.check_frame(receipt,plan)
        a.invalidate("repair:Probe:13-0000")
        self.assertFalse(receipt.exists())
        self.assertTrue(image.exists())
        self.assertEqual(len(list(self.folder.glob("*.rejected-*.json"))),1)

    def test_replaced_motion(self):
        meta = a.PROJECT/a.read(self.root/"dawn.json")["path"]
        data = a.read(self.root/"tracks.json")
        rows = data["frames"][36]["grains"]
        rows[0][1][2] += .01
        dest = self.folder/"tracks.json"
        a.save(dest,data)
        dest.with_suffix(".sha256").write_text(a.sha(dest),encoding="ascii")
        with self.assertRaises(AssertionError):
            a.check_tracks(meta,dest)

    def test_unsampled_pose_change(self):
        meta = a.PROJECT/a.read(self.root/"dawn.json")["path"]
        data = a.read(self.root/"tracks.json")
        data["frames"][71]["axe"][0][0] += .12
        dest = self.folder/"tracks.json"
        a.save(dest,data)
        dest.with_suffix(".sha256").write_text(a.sha(self.root/"tracks.json"),encoding="ascii")
        with self.assertRaisesRegex(AssertionError,"Rust evaluator"):
            a.check_tracks(meta,dest)

    def test_different_contact_grid(self):
        a.shutil.copyfile(self.root/"day.json",a.ROOT/"day.json")
        data = a.read(a.PROJECT/a.read(self.root/"sunrise.json")["path"])
        data["terrain"]["size_m"] += 1
        other = self.folder/"manifest.json"
        a.save(other,data)
        with self.assertRaises(AssertionError):
            a.patch(other)

    def test_device_and_scene_change(self):
        rec = self.root/"North/13-0000.json"
        plan = a.read(rec.parent/"plan.json")
        with self.assertRaises(ValueError):
            a.check_frame(rec,dict(plan,samples=4096))
        with self.assertRaises(ValueError):
            a.invalidate("repair:..:13-0000")

    def test_finish_after_rename(self):
        target = self.folder/"test.mp4"
        img = self.root/"kai-8-high.png"
        # Only the final rename boundary is under test.
        target.write_bytes(b"previously validated")
        stage = target.with_suffix(".pending.json")
        a.save(stage, dict(file=target.name,sha256=a.sha(target),
                           sources=[dict(file=img.name,sha256=a.sha(img))]))
        finish.render_movie(target,[img])
        self.assertFalse(stage.exists())
        self.assertTrue(target.with_suffix(".json").exists())


if __name__=="__main__":
    unittest.main()
