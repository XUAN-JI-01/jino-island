use super::*;

#[derive(Default)]
struct DropResult { added:usize, present:usize, failed:usize }
impl DropResult {
    fn summary(&self)->String {
        let Self{added,present:duplicate,failed}=*self;
        match (added,duplicate,failed) {
            (0,1,0)=>crate::tr!("该文件已在中转站中","This file is already on the shelf").into(),
            (0,_,0)=>crate::tr!("这些文件已在中转站中","These files are already on the shelf").into(),
            (0,0,_)=>crate::tr!("文件不存在或无法访问","File missing or inaccessible").into(),
            _=>{
                let parts=[(added!=0).then(||crate::tr!("已添加 {added} 个文件","Files added: {added}";)),
                    (duplicate!=0).then(||crate::tr!("{duplicate} 个已存在","Already on shelf: {duplicate}";)),
                    (failed!=0).then(||crate::tr!("{failed} 个无法添加","Could not add: {failed}";))];
                join_messages(parts)
            }
        }
    }
}
fn join_messages(parts:[Option<String>;3])->String {
    let mut result=String::new();
    for part in parts.into_iter().flatten() {
        if !result.is_empty(){result.push('，');}
        result.push_str(&part);
    }
    result
}

impl App {
    pub fn on_drop(&mut self,files:Vec<PathBuf>) {
        if !self.module_on(SHELF_PAGE) || files.is_empty(){return;}
        self.drag_saved.take();
        (self.drag_hot,self.drag_departing)=(false,false);
        if self.page!=SHELF_PAGE{self.go(SHELF_PAGE,1.);}
        use super::feedback::Action;
        let mut failure = Action::TransferFailed;
        let mut result=DropResult::default();
        for path in files {
            if !path.exists(){result.failed+=1;}
            else if self.shelf.items.contains(&path){result.present+=1;}
            else {
                match self.shelf.add(&path) {
                    Ok(()) => { self.shelf_born.insert(path,self.t); result.added+=1; }
                    Err(error) => {
                        use std::io::ErrorKind;
                        match error.kind() {
                            ErrorKind::StorageFull => failure=Action::DiskFull,
                            ErrorKind::ReadOnlyFilesystem => failure=Action::ReadOnly,
                            _ => {}
                        }
                        result.failed+=1;
                    }
                }
            }
        }
        self.say(result.summary());
        match (result.added!=0,result.failed!=0) {
            (true,mixed)=>{
                self.react_face(if mixed{failure}else{Action::TransferDone} as usize);
                self.shelf_first=self.shelf.items.len().saturating_sub(5);
                self.pet.react(PetState::Happy);
            }
            (false,true)=>self.react_face(failure as usize),
            (false,false)=>{}
        }
    }

    pub(super) fn input_field(&mut self,ui:&mut egui::Ui,origin:Pos2,cmds:&mut Vec<Cmd>) {
        let size=Vec2::new(142.,18.);
        let bounds=Rect::from_min_size(origin+Vec2::new(222.,37.),size);
        let font=theme::font(size::BODY,W::Regular);
        let hint=egui::RichText::new(crate::tr!("要做点什么？回车保存","Add a task and press Enter")).font(font.clone()).color(theme::DIM);
        let edit=egui::TextEdit::singleline(&mut self.buf).hint_text(hint).font(font).frame(false)
            .id(egui::Id::new("todo-input")).desired_width(size.x).margin(egui::Margin::ZERO).text_color(theme::WHITE);
        let field=ui.put(bounds,edit);
        if !self.todo_input_focused {
            self.todo_input_focused=true;
            field.request_focus();
            cmds.push(Cmd::Focus);
        } else if self.adding && self.buf.trim().is_empty() && !ui.ctx().viewport(|v|v.ime_owns_keys) {
            let outside=field.clicked_elsewhere() || ui.input(|i|i.events.contains(&egui::Event::WindowFocused(false)));
            if outside {field.surrender_focus();self.cancel_edit();return;}
        }
        if !ui.input(|i|i.key_pressed(egui::Key::Enter)){return;}
        let text=self.buf.trim();
        let inserted=if text.is_empty(){false} else if let Some(index)=self.editing {
            if let Some(item)=self.todos.items.get_mut(index){item.text=text.to_owned();self.todos.save();}
            false
        }else{
            self.todos.items.insert(0,model::TodoItem::new(text.to_owned()));
            self.todo_first=0;
            self.todo_pop.vel+=6.;
            self.todos.save();
            true
        };
        if !text.is_empty() {self.feedback(super::feedback::Action::Save);}
        self.cancel_edit();
        if inserted {self.open_task_reminder(0);}
    }
}
