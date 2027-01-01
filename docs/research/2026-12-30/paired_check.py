"""Smoke-test the paired workshop kit with a local Frameflow binary.

python -B paired_check.py <binary> <extracted kit directory> <new result.json>
"""
from pathlib import Path
import hashlib
import json
import sys
import array
import statistics

from reproduce import check, ff, workspace, server, upload, send


def frames_with_gold(file, x, y):
    pixels = ff('-i', file, '-vf', f'crop=6:6:{x}:{y},scale=1:1,format=rgb24', '-f','rawvideo','-')
    return [i for i,(r,g,b) in enumerate(zip(pixels[::3],pixels[1::3],pixels[2::3]))
            if r>226 and 162<g<236 and b<150]


def check_audio(file, blocks):
    pcm = array.array('h', ff('-i', file, '-map', '0:a:0','-ar','8000','-ac','1','-f','s16le','-'))
    power = [int(statistics.pstdev(pcm[i*40000:(i+1)*40000])) for i in range(blocks)]
    assert min(power)>120, power


def test(exe, kit, key):
    root = kit/key
    src = root/'本期主片.mp4'
    check(src,1200,(720,1280))
    check_audio(src,8)
    answer, sec = ('C021',25) if key=='X' else ('C116',9)
    original = (root/'初稿.srt').read_text(encoding='utf-8-sig')
    assert original.count('栖目')==1 and original.count('待处理')==1
    sound = original.replace('栖目','栖木')
    result = {'input_frames':1200, 'clips':{}, 'previews':{}}
    for path in sorted(root.glob('C*.mp4')):
        check(path,900,(720,550),False)
        gold = frames_with_gold(path,376,312)
        assert len(gold)==30 and gold==list(range(gold[0],gold[0]+30)), (path,gold[:3],len(gold))
        assert gold[0]%30==0
        result['clips'][path.stem]=gold[0]//30
    assert result['clips'][answer]==sec
    with workspace() as tmp, server(exe,Path(tmp)) as (c,base):
        api=base+'/api/studio/timelines'
        task=upload(c,base,'import',src.name,src.read_bytes())
        project=send(c,api,json={'kind':'task','id':task['id']})
        url=api+'/'+project['id']
        pic=upload(c,base,'materials','still.png',(root/'示意图.png').read_bytes())
        film=upload(c,base,'materials',answer+'.mp4',(root/(answer+'.mp4')).read_bytes())

        def layer(start, material, pos=0):
            return dict(start=start*30,frames=90,content=dict(kind='overlay',
                       media={'material':material['id']},width=90,x=50,y=50,in_frame=pos*30))
        def update(p, ops):
            return send(c,url,json=dict(revision=p['revision'],ops=ops))
        ready=update(project,[dict(op='import_srt',srt=sound),dict(op='layer',item=layer(20,pic))])
        assert len(ready['transcript'])==8 and ready['frames']==1200
        ops=send(c,url+'/suggest',json=dict(revision=ready['revision'],clip=1,playhead=0,
                                       prompt='剪掉第3句',ripple=True))['ops']
        rough=update(ready,ops)
        assert len(rough['transcript'])==7 and rough['frames']==1050
        assert rough['timeline']['layers'][0]['start']==450
        revised=update(rough,[dict(op='layer',index=1,item=layer(15,film,sec-2))])
        expected=(kit/'参考'/'上期.srt').read_text(encoding='utf-8-sig').strip()
        expected=expected.replace('待处理','已完成' if key=='X' else '已星标').replace('三条','六条' if key=='X' else '八条')
        for i,(aspect,size) in enumerate([('vertical',(360,640)),('square',(360,360))]):
            if revised['timeline']['aspect']!=aspect:
                revised=update(revised,[dict(op='canvas',aspect=aspect)])
            assert revised['frames']==1050 and revised['timeline']['layers'][0]['start']==450
            sub=c.get(url+'/transcript.srt',timeout=15).content.decode('utf-8-sig').strip().replace('\r','')
            assert sub==expected,(sub,expected)
            file=Path(tmp)/(aspect+'.mp4')
            preview=c.post(url+'/preview',json={'revision':revised['revision']},timeout=150)
            preview.raise_for_status()
            file.write_bytes(preview.content)
            check(file,1050,size)
            check_audio(file,7)
            gold=frames_with_gold(file,size[0]//2+12,size[1]//2+10)
            assert gold==list(range(510,540)),(aspect,len(gold),gold[:4],gold[-4:])
            result['previews'][aspect]=dict(size=size,frames=1050,cues=7,srt_exact=True,
                                          gold_count=len(gold),gold_start=gold[0],active_blocks=7)
            print(key,aspect,result['previews'][aspect],flush=True)
    return result


if __name__=='__main__':
    exe,kit,dest=[Path(p).resolve() for p in sys.argv[1:]]
    assert not dest.exists()
    report={'binary_sha256':hashlib.sha256(exe.read_bytes()).hexdigest()}
    ref=kit/'参考'/'上期参考.mp4'
    check(ref,1050,(720,1280))
    check_audio(ref,7)
    ref_gold=frames_with_gold(ref,386,658)
    assert ref_gold==list(range(510,540)),(len(ref_gold),ref_gold[:3],ref_gold[-3:])
    for key in ['X','Y']:
        report[key]=test(exe,kit,key)
    with dest.open('x',encoding='utf8') as out:
        json.dump(report,out,ensure_ascii=False,indent=2)
        out.write('\n')
