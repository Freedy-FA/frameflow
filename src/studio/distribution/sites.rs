//! Fixed official creator pages. The API never accepts a URL, browser port,
//! selector, script or a filesystem path from a distribution request.
use anyhow::{Result, bail};
use reqwest::Url;
pub(super) struct Site {
    pub home: &'static str,
    pub upload: &'static str,
    pub manage: &'static str,
    pub work_hosts: &'static [&'static str],
}
impl Site {
    pub fn work_link(&self, input: &str) -> Option<String> {
        let mut url = Url::parse(input).ok()?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || !self.work_hosts.contains(&url.host_str()?)
            || url.path().len() < 3
            || input.len() > 2048
        {
            return None;
        }
        url.set_fragment(None);
        url.set_query(None);
        Some(url.to_string())
    }
}

pub(super) fn site(code: &str) -> Result<Site> {
    let s = match code {
        "douyin" => Site {
            home: "https://creator.douyin.com/creator-micro/home",
            upload: "https://creator.douyin.com/creator-micro/content/post/video?enter_from=publish_page",
            manage: "https://creator.douyin.com/creator-micro/content/manage",
            work_hosts: &["www.douyin.com", "v.douyin.com", "creator.douyin.com"],
        },
        "wechat_channels" => Site {
            home: "https://channels.weixin.qq.com/platform",
            upload: "https://channels.weixin.qq.com/platform/post/create",
            manage: "https://channels.weixin.qq.com/platform/post/list",
            work_hosts: &["channels.weixin.qq.com", "weixin.qq.com"],
        },
        "bilibili" => Site {
            home: "https://member.bilibili.com/platform/home",
            upload: "https://member.bilibili.com/platform/upload/video/frame/",
            manage: "https://member.bilibili.com/platform/upload-manager/article",
            work_hosts: &["www.bilibili.com", "b23.tv", "member.bilibili.com"],
        },
        "baijiahao" => Site {
            home: "https://baijiahao.baidu.com/builder/rc/home",
            upload: "https://baijiahao.baidu.com/builder/rc/edit?type=videoV2",
            manage: "https://baijiahao.baidu.com/builder/rc/content",
            work_hosts: &["baijiahao.baidu.com", "haokan.baidu.com"],
        },
        "toutiao" => Site {
            home: "https://mp.toutiao.com/profile_v4/index",
            upload: "https://mp.toutiao.com/profile_v4/xigua/upload-video",
            manage: "https://mp.toutiao.com/profile_v4/manage/content/all",
            work_hosts: &["www.toutiao.com", "www.ixigua.com", "mp.toutiao.com"],
        },
        "kuaishou" => Site {
            home: "https://cp.kuaishou.com/profile",
            upload: "https://cp.kuaishou.com/article/publish/video?tabType=1",
            manage: "https://cp.kuaishou.com/article/manage/video",
            work_hosts: &["www.kuaishou.com", "v.kuaishou.com", "cp.kuaishou.com"],
        },
        "xiaohongshu" => Site {
            home: "https://creator.xiaohongshu.com/new/home",
            upload: "https://creator.xiaohongshu.com/publish/publish?from=menu&target=video",
            manage: "https://creator.xiaohongshu.com/new/note-manager",
            work_hosts: &[
                "www.xiaohongshu.com",
                "xhslink.com",
                "creator.xiaohongshu.com",
            ],
        },
        "tomato_video" => Site {
            home: "https://pugc.yueduwuxian.com/fqvideo/login",
            upload: "https://pugc.yueduwuxian.com/fqvideo/home/publish-video",
            manage: "https://pugc.yueduwuxian.com/fqvideo/home/video-list",
            work_hosts: &["pugc.yueduwuxian.com", "fanqienovel.com"],
        },
        _ => bail!("不支持的发布平台"),
    };
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_package_platforms_have_creator_pages() {
        for (code, _) in crate::publish::PLATFORMS {
            let s = site(code).unwrap();
            let origin = Url::parse(s.upload).unwrap().origin();
            for link in [s.home, s.manage, s.upload] {
                let u = Url::parse(link).unwrap();
                assert_eq!(u.scheme(), "https");
                assert_eq!(u.origin(), origin);
            }
            for bad in [
                "file:///media",
                "https://www.douyin.com.other.org/test",
                "https://user@www.douyin.com/video/1",
                "http://www.douyin.com/video/2",
            ] {
                assert!(s.work_link(bad).is_none());
            }
        }
        assert!(site("https://example.com").is_err());
    }
}
