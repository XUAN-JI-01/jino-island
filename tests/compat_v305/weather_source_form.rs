#[cfg(test)]
impl State {
    pub(crate) fn mock_verified(&mut self){
        self.host="example.re.qweatherapi.com".into();
        self.tested=Some(Client::new(&self.host,"fake-test-key",Arc::new(AtomicBool::new(true))).unwrap());
        self.picked=Some(Location{position:crate::weather::Position{lat:30.42,lon:119.99,label:"余杭".into(),region:"浙江省 · 杭州市".into()},timezone:"Asia/Shanghai".into()});
    }
    pub(crate) fn mock_choose_city(&mut self,location:Location){self.choose_city(location);}
    pub(crate) fn mock_search_results(&mut self,locations:Vec<Location>){
        let(tx,rx)=std::sync::mpsc::channel();self.search=Some(rx);self.search_input=(self.query.trim().into(),self.province.trim().into());self.search_sent=true;
        tx.send(Ok(qweather::Search{locations,credits:vec![]})).unwrap();self.poll(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qweather_city_autocomplete_debounces_deduplicates_and_discards_old_results(){
        let mut state=State::default();state.mock_verified();state.query="杭".into();
        assert!(!state.search_due(1.0));assert!(!state.search_due(1.44));assert!(state.search_due(1.46));
        state.search();assert!(!state.search_due(5.0),"同一个关键词只能自动请求一次");
        let(tx,rx)=std::sync::mpsc::channel();state.search=Some(rx);
        tx.send(Ok(qweather::Search{locations:vec![state.picked.clone().unwrap()],credits:vec![]})).unwrap();
        state.query="宁".into();assert!(!state.search_due(6.0));state.poll(true);assert!(state.results.is_empty(),"旧输入的候选不能覆盖新输入");
        assert!(state.search_due(6.5));state.search();state.province="浙江".into();assert!(!state.search_due(7.0));assert!(state.search_due(7.5));
        state.poll(false);assert!(!state.search_due(100.0),"关闭模块后不能自动搜索");
    }
}
