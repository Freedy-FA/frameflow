"""Compare what two editing paths do with one file and an event time.

Run each arm independently. No remote models, installed GUI apps or real footage.
For 'clipatlas', add the pinned checkout and its modules/finecut to PYTHONPATH.
"""
from argparse import ArgumentParser
import hashlib
import json
from pathlib import Path
import time
from uuid import uuid4

REVISION = "ee9959ca8082a1b2d4fdbb4bb73b5fcc4edb608e"


def frameflow(exe):
    from reproduce import check, ff, send, server, upload, workspace
    with workspace() as tmp, server(exe, Path(tmp)) as (c, base):
        p = Path(tmp)
        # At 30 fps, frames 750 through 779 are gold. Every other frame is teal.
        for name, duration, colour in [('demo', 30, 'teal'), ('target', 3, 'gold')]:
            ff('-f', 'lavfi', '-i', f'color=c={colour}:s=480x270:r=30:d={duration}',
               '-vf', "drawbox=color=gold:t=fill:enable='between(n,750,779)'",
               '-c:v', 'libx264', '-pix_fmt', 'yuv420p', p / f'{name}.mp4')
        task = upload(c, base, 'import', 'target.mp4', (p / 'target.mp4').read_bytes())
        film = upload(c, base, 'materials', 'demo.mp4', (p / 'demo.mp4').read_bytes())
        url = base + '/api/tasks/' + task['id']
        send(c, url + '/analyze', json={'scene_threshold': .15, 'min_shot_seconds': .4})
        for _ in range(200):
            task = c.get(url, timeout=10).json()
            if task.get('analysis'):
                break
            time.sleep(.1)
        shots = task['analysis']['shots']
        assert len(shots) == 1 and abs(shots[0]['duration_seconds'] - 3) < .01
        projects = base + '/api/studio/timelines'

        def count_gold(file):
            pix = ff('-i', file, '-vf', 'crop=8:8,scale=1:1,format=rgb24',
                     '-f', 'rawvideo', '-')
            return [i for i, red in enumerate(pix[::3]) if red > 180]

        assert count_gold(p / 'demo.mp4') == list(range(750, 780))
        results = {}
        for name, word, at in [('filename', 'demo', None), ('no_filter', '', None),
                               ('manual', 'demo', 23), ('manual_wrong', 'demo', 12)]:
            choice = dict(index=shots[0]['index'], keyword=word, material_id=None)
            if at is not None:
                choice.update(material_id=film['id'], in_seconds=at)
            row, = send(c, url + '/match-materials', json={
                'choices': [choice], 'expected_updated_at': task['updated_at']})
            assert row['material_id'] == film['id']
            pos = row['in_seconds']
            plan = dict(title='验证亮灯时间', description='测试', tags=[], scenes=[
                dict(seconds=3, start=pos, visual='亮灯', keyword='demo',
                     line='指示灯变成金色', material_id=row['material_id'])])
            stage = send(c, projects, json=dict(kind='storyboard', subtitles=False,
                                               aspect='landscape', plan=plan))
            r = c.post(projects + '/' + stage['id'] + '/preview',
                       json={'revision': stage['revision']}, timeout=90)
            r.raise_for_status()
            preview = p / f'{name}.mp4'
            preview.write_bytes(r.content)
            check(preview, 90, (640, 360), False)
            frames = count_gold(preview)
            results[name] = dict(start_seconds=pos, gold_frames=len(frames),
                                 first_gold_frame=frames[0] if frames else None)
        return dict(sha256=hashlib.sha256(exe.read_bytes()).hexdigest(), cases=results)


def clipatlas():
    from clipatlas.integrations.finecut.review import rematch
    from clipatlas.roughcut.models import PlannerSettings, RoughCutPlan, ScriptBeat
    from finecut.models import Clip, MediaReference, TimelineDocument, Track
    results = {}
    for case in ['file_only', 'time_mark', 'wrong_mark', 'occupied', 'too_long', 'no_fit',
                 'locked', 'rejected', 'missing_file']:
        project, audio, media = uuid4(), uuid4(), uuid4()
        # The candidate describes the same 30-second interval. It is supplied,
        # not inferred from pixels. The file lookup is a test double.
        candidate = dict(requirement_id='indicator', candidate_type='window',
                         video_id=str(media), start_ms=0, end_ms=30000,
                         match_level='DIRECT', preliminary_level='strong_candidate')
        if case != 'file_only':
            start = 14000 if case == 'wrong_mark' else 25000
            candidate.update(anchor_start_ms=start, anchor_end_ms=start + 1000)
        if case == 'too_long':
            candidate.update(anchor_start_ms=22000, anchor_end_ms=27000)
        if case == 'no_fit':
            candidate.update(start_ms=24500, end_ms=26500)
        if case == 'rejected':
            candidate.update(preliminary_level='unmatched_candidate')
        beat = ScriptBeat(project_id=project, narration_track_id=audio, sequence=0,
                          text='指示灯变成金色', timeline_start_ms=0, timeline_end_ms=3000,
                          target_duration_ms=3000, query_text='亮灯',
                          retrieval_intent={'candidate_matrix': [candidate]})
        plan = RoughCutPlan(project_id=project, narration_track_id=audio, narration_revision=1,
                            revision=1, total_duration_ms=4000, settings=PlannerSettings(),
                            beats=[beat], clips=[])
        target = Clip(source_id='old', source_path='old.mp4', timeline_start_ms=0,
                      duration_ms=3000, source_in_ms=0, source_out_ms=3000, locked=case=='locked')
        other = Clip(source_id=str(media), source_path='demo.mp4', timeline_start_ms=3000,
                     duration_ms=1000, source_in_ms=23000 if case=='occupied' else 5000,
                     source_out_ms=24000 if case=='occupied' else 6000)
        doc = TimelineDocument(project_id=project, source_plan_id=plan.id, width=480, height=270,
                               fps=30, duration_ms=4000, tracks=[Track(kind='video', clips=[target, other])])
        before = doc.model_dump()

        def lookup(ids):
            if case == 'missing_file':
                return {}
            return {k: MediaReference(media_id=k, source_uri='demo.mp4') for k in ids}

        try:
            output = rematch(plan, doc, {target.id}, lookup)
        except ValueError as error:
            if case != 'locked' or '解锁' not in str(error):
                raise
            assert doc.model_dump() == before
            results[case] = dict(action='blocked')
            continue
        assert doc.model_dump() == before and output.tracks[0].clips[1] == other
        new = output.tracks[0].clips[0]
        assert new.duration_ms == 3000 and new.timeline_start_ms == 0
        if new.source_id == 'old':
            results[case] = dict(action='unchanged')
        else:
            assert new.source_id == str(media)
            overlap = max(0, min(26000, new.source_out_ms) - max(25000, new.source_in_ms))
            results[case] = dict(action='replaced', start_ms=new.source_in_ms,
                                 end_ms=new.source_out_ms, event_overlap_ms=overlap)
    return dict(revision=REVISION, candidate='supplied, no visual model', cases=results)


if __name__ == '__main__':
    parser = ArgumentParser()
    parser.add_argument('tool', choices=('frameflow', 'clipatlas'))
    parser.add_argument('out', type=Path)
    parser.add_argument('--exe', type=Path)
    args = parser.parse_args()
    if args.tool == 'frameflow' and not args.exe:
        parser.error('missing --exe')
    data = frameflow(args.exe.resolve()) if args.tool == 'frameflow' else clipatlas()
    with args.out.open('x', encoding='utf-8') as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write('\n')
    print(data)
