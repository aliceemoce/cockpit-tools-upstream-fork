/**
 * i1 注入块 — store 绑定 + Toast 通知系统
 * ==========================================
 *
 * 注入位置：workbench.desktop.main.js
 * 注入锚点：this.cache=await this.database.getItems()))  之后
 * 标记：/*i1s*/ ... /*i1e*/
 *
 * 功能：
 *   1. 捕获 Cursor 内部的 store 对象（具备 get/set 方法）
 *   2. 创建 Toast 通知系统（$csSuccess / $csError / $csWarning 等）
 *   3. 在 Cursor UI 中显示操作反馈（换号成功/失败/加载中等）
 *
 * 来源：从已注入的 Cursor 3.5.33 workbench.desktop.main.js 提取
 */

/*i1s*/
/**
 * CursorXuBei i1 注入块 — store 绑定 + Toast 通知系统
 * ================================================
 *
 * 本文件是注入到 workbench.desktop.main.js 中的第一段代码。
 * 插入位置：database.getItems 缓存赋值之后。
 *
 * 功能：
 *   1. 绑定 Cursor 内部 store（服务容器）到全局变量
 *   2. 创建 Toast 通知系统（成功/错误/警告/信息/加载）
 *   3. 提供全局 API（window.$csSuccess 等）
 *
 * 注入标记：
 *   /*i1s*\/ — 注入开始
 *   /*i1e*\/ — 注入结束
 *
 * 依赖关系：
 *   - 需要 Cursor 内部的 store/notificationService
 *   - 被 i2 块（CursorSeamless 轮询引擎）使用
 *
 * 版本: 13.3.6-re
 * 来源: 从已注入 Cursor 3.5.33 的 workbench.desktop.main.js 提取
 */
;(function (e) {
    try {
        // ─── 1. store 绑定 ───
        // 如果 window.store 尚未设置，且当前上下文有 get/set 方法
        // （说明 this 指向 Cursor 内部的 store 对象），则绑定到全局
        if (
            !window.store &&
            e &&
            typeof e.get === 'function' &&
            typeof e.set === 'function'
        ) {
            window.store = e;

            // ─── 2. Toast 通知系统初始化 ───
            // 仅在 $csSuccess 未定义时初始化（防止重复注入）
            if (!window.$csSuccess) {
                (function () {
                    // ─── 2.1 通知容器管理 ───
                    let container = null;   // 通知容器 DOM 元素
                    let counter = 0;        // 通知 ID 计数器

                    /**
                     * 初始化通知容器
                     * 创建固定定位在右上角的 flex 容器
                     */
                    function initContainer() {
                        if (!container) {
                            container = document.createElement('div');
                            container.id = 'cs-notifications';
                            container.style.cssText = [
                                'position:fixed',
                                'top:20px',
                                'right:20px',
                                'z-index:999999',
                                'display:flex',
                                'flex-direction:column',
                                'gap:8px',
                                'max-width:400px',
                            ].join(';');
                            document.body.appendChild(container);

                            // 注入动画样式（仅一次）
                            if (!document.getElementById('cs-notification-styles')) {
                                const style = document.createElement('style');
                                style.id = 'cs-notification-styles';
                                style.textContent = [
                                    // 从右侧滑入
                                    '@keyframes csSlideInRight {',
                                    '  from { transform: translateX(450px); opacity: 0 }',
                                    '  to   { transform: translateX(0);    opacity: 1 }',
                                    '}',
                                    // 向右侧滑出
                                    '@keyframes csSlideOutRight {',
                                    '  from { transform: translateX(0);    opacity: 1 }',
                                    '  to   { transform: translateX(450px); opacity: 0 }',
                                    '}',
                                    // 不确定进度条动画
                                    '@keyframes csProgressIndeterminate {',
                                    '  0%   { transform: translateX(-100%) }',
                                    '  100% { transform: translateX(400%) }',
                                    '}',
                                ].join('\n');
                                document.head.appendChild(style);
                            }
                        }
                        return container;
                    }

                    // ─── 2.2 通知创建 ───

                    /**
                     * 创建一条通知
                     * @param {string} msg - 通知消息文本
                     * @param {string} type - 通知类型：success/error/warning/info
                     * @param {Object} opts - 选项
                     * @param {boolean} opts.loading - 是否显示加载进度条
                     * @param {number} opts.duration - 自动关闭时间（ms），默认 5000
                     * @returns {number} 通知 ID
                     */
                    function createNotification(msg, type, opts) {
                        opts = opts || {};
                        const cont = initContainer();
                        const id = ++counter;

                        // 通知根元素
                        const n = document.createElement('div');
                        n.dataset.id = id;

                        // 类型样式映射
                        const styles = {
                            success: { color: '#4ec9b0', icon: '\u2713', borderColor: '#4ec9b0' },
                            error:   { color: '#f48771', icon: '\u2715', borderColor: '#f48771' },
                            warning: { color: '#cca700', icon: '\u26A0', borderColor: '#cca700' },
                            info:    { color: '#3794ff', icon: '\u2139', borderColor: '#3794ff' },
                        };
                        const st = styles[type] || styles.info;

                        // 通知主体样式
                        n.style.cssText = [
                            'background:#ffffff',
                            'border:1px solid #e2e8f0',
                            `border-left:3px solid ${st.borderColor}`,
                            'padding:12px 16px',
                            'border-radius:6px',
                            'box-shadow:0 4px 12px rgba(15,23,42,.08)',
                            'display:flex',
                            'align-items:flex-start',
                            'gap:12px',
                            'animation:csSlideInRight .3s ease-out',
                            'min-width:350px',
                        ].join(';');

                        // 图标元素（圆形背景 + 符号）
                        const iconEl = document.createElement('div');
                        iconEl.style.cssText = [
                            'width:20px', 'height:20px', 'border-radius:50%',
                            `background:${st.color}`,
                            'color:#ffffff',
                            'display:flex', 'align-items:center', 'justify-content:center',
                            'font-size:12px', 'font-weight:bold', 'flex-shrink:0',
                            'margin-top:2px',
                        ].join(';');
                        iconEl.textContent = st.icon;

                        // 内容区域
                        const content = document.createElement('div');
                        content.style.cssText = 'flex:1;display:flex;flex-direction:column;gap:8px';

                        // 消息文本
                        const messageEl = document.createElement('div');
                        messageEl.style.cssText = [
                            'color:#1e293b',
                            'font-size:13px',
                            'line-height:1.4',
                            'font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif',
                        ].join(';');
                        messageEl.textContent = msg;
                        content.appendChild(messageEl);

                        // 加载进度条（可选）
                        if (opts.loading) {
                            const progressBar = document.createElement('div');
                            progressBar.style.cssText = [
                                'width:100%', 'height:2px',
                                'background:rgba(15,23,42,.08)',
                                'border-radius:1px', 'overflow:hidden',
                                'margin-top:4px',
                            ].join(';');

                            const progressFill = document.createElement('div');
                            progressFill.style.cssText = [
                                'height:100%',
                                `background:${st.color}`,
                                'width:100%',
                                'animation:csProgressIndeterminate 1.5s ease-in-out infinite',
                            ].join(';');
                            progressBar.appendChild(progressFill);
                            content.appendChild(progressBar);
                        }

                        // 关闭按钮
                        const closeBtn = document.createElement('button');
                        closeBtn.textContent = '\u2715';
                        closeBtn.style.cssText = [
                            'background:transparent', 'border:none',
                            'color:#94a3b8', 'font-size:16px',
                            'cursor:pointer', 'padding:4px',
                            'width:24px', 'height:24px',
                            'display:flex', 'align-items:center', 'justify-content:center',
                            'border-radius:4px',
                        ].join(';');
                        closeBtn.onclick = () => removeNotification(id);

                        // 组装
                        n.appendChild(iconEl);
                        n.appendChild(content);
                        n.appendChild(closeBtn);
                        container.appendChild(n);

                        // 非加载类型自动关闭
                        if (!opts.loading) {
                            setTimeout(() => removeNotification(id), opts.duration || 5000);
                        }

                        return id;
                    }

                    // ─── 2.3 通知移除 ───

                    /**
                     * 移除指定 ID 的通知
                     * @param {number} id - 通知 ID
                     */
                    function removeNotification(id) {
                        if (!container) return;
                        const n = container.querySelector(`[data-id="${id}"]`);
                        if (n) {
                            // 播放滑出动画后移除 DOM
                            n.style.animation = 'csSlideOutRight .3s ease-in';
                            setTimeout(() => {
                                if (n.parentNode) {
                                    n.parentNode.removeChild(n);
                                }
                                // 容器为空时移除容器
                                if (container.children.length === 0 && container.parentNode) {
                                    container.parentNode.removeChild(container);
                                    container = null;
                                }
                            }, 300);
                        }
                    }

                    // ─── 2.4 全局 API ───
                    // 将通知函数暴露到 window 全局

                    /** 成功通知 */
                    window.$csSuccess = (msg, opts) => createNotification(msg, 'success', opts);

                    /** 错误通知 */
                    window.$csError = (msg, opts) => createNotification(msg, 'error', opts);

                    /** 警告通知 */
                    window.$csWarning = (msg, opts) => createNotification(msg, 'warning', opts);

                    /** 信息通知 */
                    window.$csInfo = (msg, opts) => createNotification(msg, 'info', opts);

                    /** 加载通知（带进度条，不自动关闭） */
                    window.$csLoading = (msg) => createNotification(msg, 'info', { loading: true });

                    /** 关闭加载通知 */
                    window.$csHideLoading = (id) => removeNotification(id);
                })();
            }

            console.log('[CursorSeamless] init done, store bound');
        }
    } catch (_e) {
        console.warn('[CursorSeamless] i1 error:', _e);
    }
})(this);
/*i1e*/
