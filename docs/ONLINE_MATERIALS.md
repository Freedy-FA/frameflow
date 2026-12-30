# 在线素材接口

- [Wikimedia Commons](https://commons.wikimedia.org/) 通过 MediaWiki 的 [Imageinfo](https://www.mediawiki.org/wiki/API:Imageinfo) 读取缩略图、作者及许可字段。全文搜索繁忙时尝试 [Categorymembers](https://www.mediawiki.org/wiki/API:Categorymembers) 分类查询。素材可能要求署名、注明修改或按相同方式共享，应打开来源页逐项核对。
- [Pexels API](https://www.pexels.com/api/documentation/) 使用服务端密钥查找视频，保留作者与作品页，并提供 [Pexels 许可](https://www.pexels.com/license/) 入口。
- 素材站在手动检索或确认自动补齐在线素材时接收关键词。单片工具可手选结果，AI 分镜可以按时长和已用来源选取候选。服务端按缓存中的地址下载并检查文件，不接受客户端提交的任意下载地址。服务条款、素材授权与本项目的代码许可分别适用。
