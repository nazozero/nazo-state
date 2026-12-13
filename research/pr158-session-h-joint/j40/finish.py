from pathlib import Path
p=Path('delta/src/byte_memory/mod.rs')
s=p.read_text()
def edit(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a))
    s=s.replace(a,b)
edit('''        let (t, at, retired) = match change {''','''        let finish = |table: &Table, at| {
            self.note_search_post_image(table, h, key);
            self.note(s, key, at);
        };
        let (t, at, retired) = match change {''')
edit('''|table, at| {
                        self.note_search_post_image(table,h,key);
                        self.note(s,key,at);
                    }''','''finish''')
edit('''        self.note_search_post_image(&t, h, key);
        self.note(s, key, at);
        drop(t);
        drop(retired);
        out''','''        finish(&t, at);
        drop(t);
        drop(retired);
        out''')
p.write_text(s)
