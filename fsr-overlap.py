from pathlib import Path
import ast, os, subprocess as sp, tempfile
def show(rev,path):
    return sp.check_output(['git','show',rev+':'+path],text=True)
def part(s,a,b):
    i=s.index(a); return s[i:s.index(b,i)]
gpu='crates/larp-gpu/src/'
ours='14bcf808d3e81e4eb0da2dfe0dd5f7355bad2424'; batch='1a505ccdba35f6598f28fd2d148b9b0db682e0bd'
s=show(ours,gpu+'fsr.rs'); b=show(batch,gpu+'fsr.rs'); barriers=show(batch,gpu+'barriers.rs')
header='        let named = title.resources'
group=part(b,'        let mut transitions = [crate::barriers::Transition','        let host: Vec').replace('.zip(&moved)', '.zip(moved.iter())')
restore=part(b[b.index('                    missing = ?missing,'):],'        for t in transitions.iter_mut()', '        let Some(result)')
original_single=part(s,'        for &(i, from, to) in moved','        let host =')
orig_restore=part(s[s.index('                    missing = ?missing,'):],'        for &(i, from, to) in moved','        let Some(result)')
combined=s.replace(original_single,group).replace(orig_restore,restore)
assert combined.count('crate::barriers::title_transitions(list, transitions)') == 2
assert 'let host = std::array::from_fn' in combined and 'let missing = missing_slots' in combined
def variant(name,code):
    const=part(code,'const RESOURCE_COUNT:' if 'const RESOURCE_COUNT:' in code else 'const OUTPUT:', '/// '+chr(96)+'FFX_UPSCALE_ENABLE')
    return ('mod '+name+' {use super::*;\n'+const+part(code,'fn legacy_state(', 'fn once_failed(')
            +'\npub fn run(list:&List,title:Title) {\n'+part(code,header, '        let mut result = None;')
            +'\nif missing.is_empty(){let mut d=title;\n'+part(code, '            for (i, resource) in d.resources','            crate::cardzones::own(list, card_name')
            +'\nfor(i,r)in d.resources.iter().enumerate(){list.event(4,i,r.resource as u32,r.state);} } else {for &i in missing.iter(){list.event(5,i,0,0);}}\n'
            +restore+'\n}}\n')
template=show('4188caaf4c1442baee2e1f498785d09faa8bcb46','fsr-replay.py')
common=next(ast.literal_eval(x.value) for x in ast.parse(template).body if isinstance(x,ast.Assign) and any(isinstance(t,ast.Name) and t.id=='COMMON' for t in x.targets))
basic=part(common,'use std::alloc', 'mod barriers {')
basic+='mod host {pub type FastSet<T> = std::collections::HashSet<T>;} mod barriers {use super::*;\n'
basic+=part(barriers,'#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub(crate) struct Transition','/// The legacy transitions')+'\nconst MOST_RECORDS:u32=1024;\n'
basic+=part(barriers,"fn transition_runs<'a>(", '/// The title')+'\n'
basic+=r'''
pub fn title_transitions(list:&List, ts:&[Transition]){
    let mut seen=Default::default();
    for run in transition_runs(ts,&mut seen){
        list.event(8,run.len(),0,0);
        for t in run {assert_eq!(t.subresource,u32::MAX);list.event(1,t.resource,t.before,t.after);}
    }
}
}
'''
basic+=part(common,'fn title(', 'type Run=')
main=r'''
fn trace(t:Title,f:fn(&List,Title))->Vec<(u8,usize,u32,u32)>{
    let list=List{trace:Some(RefCell::new(vec![]))};
    f(&list,t); list.trace.unwrap().into_inner()
}
fn main(){
    let mut n=0u64;
    for ready in 0..128u8 {for valid in 0..128u8 {
        for aliases in [0,1,2,3] {
            let mut t=title(127,127,valid,ready);
            if aliases&1!=0 {t.resources[4].resource=t.resources[1].resource;}
            if aliases&2!=0 {t.resources[6].resource=t.resources[2].resource;}
            let base=trace(t,before::run);
            assert_eq!(base,trace(t,after::run),"ready={ready} valid={valid} aliases={aliases}");
            if valid==127 && ready==0 && aliases==0 {assert_eq!(base.iter().filter(|e|e.0==8).map(|e|e.1).collect::<Vec<_>>(),[7,7]);}
            if valid==127 && ready==0 && aliases==3 {assert_eq!(base.iter().filter(|e|e.0==8).map(|e|e.1).collect::<Vec<_>>(),[4,3,4,3]);}
            n+=1;
        }
    }}
    println!("{n} CPU trace comparisons passed. 7 distinct transitions: groups [7,7]. Two repeat slots: groups [4,3,4,3].");
}
'''
with tempfile.TemporaryDirectory() as d:
    p=Path(d)/'compare.rs';p.write_text(basic+variant('before',b)+variant('after',combined)+main)
    out=Path(d)/('run.exe' if os.name=='nt' else 'run')
    sp.run([os.environ.get('REPLAY_RUSTC','rustc'),'--edition=2024','-Awarnings','-C','opt-level=3',str(p),'-o',str(out)],check=True)
    sp.run([str(out)],check=True)
