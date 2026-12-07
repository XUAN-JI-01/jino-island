# 豆包方舟会话接入

在使用豆包模型的方舟 Responses API 客户端中转发响应生命周期。程序用响应 ID 关联同一项任务。示例只转交状态，因此不会在 AI 列表产生空的完成提醒。只转发 ID、模型名和事件类型，提示词、对话正文和 API 密钥留在调用方。桌面版豆包可以通过 Windows 通知进入消息页；方舟的会话状态来自自己的 API 调用。

将本目录的 `island_events.py` 放到已有的 Python 客户端旁，给 `report` 传入实际解压的主程序路径和事件字典。例如在现有的流式循环中使用以下写法。代码沿用你已经登录或配置好的方舟客户端。

~~~python
from island_events import report

island = r"D:\Apps\Jino的小岛\Jino的小岛.exe"
for event in stream:
    report(island, event.model_dump() if hasattr(event, "model_dump") else event)
    # 继续处理自己的事件。
~~~

支持开始、进行中、完成、失败和未完成五种事件。接入仅观察任务状态。工具调用的审批由方舟宿主处理。[方舟 Responses 生命周期](https://docs.volcengine.com/docs/ark/response-lifecycle?lang=zh)
