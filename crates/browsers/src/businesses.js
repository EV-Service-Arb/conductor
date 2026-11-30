(() => {
	const next = document.querySelector('[data-paginate="next"] [role="button"]');
	const rows = [...document.querySelectorAll('tbody tr[data-ulid]')].map(tr => {
		const link = tr.querySelector('a[href*="/n/"]');
		const cell = link?.closest('td');
		const before = cell?.previousElementSibling;
		return {
			link: link?.getAttribute('href') ?? null,
			name: link?.firstElementChild?.textContent ?? null,
			address: link?.querySelector('br + span')?.textContent ?? null,
			store_code: before && !before.querySelector('[role="checkbox"]') ? before.textContent : null,
			status: cell?.nextElementSibling?.textContent ?? null,
			verify: tr.querySelector('a[href*="/verify/l/"]') !== null,
		};
	});
	return {
		range: next?.closest('[data-paginate]').parentElement.firstElementChild.textContent ?? null,
		next: next ? next.getAttribute('aria-disabled') !== 'true' : null,
		account: document.querySelector('[aria-label^="Google Account:"]')?.getAttribute('aria-label') ?? null,
		rows,
		text: document.body?.innerText.slice(0, 300) ?? '',
	};
})()
