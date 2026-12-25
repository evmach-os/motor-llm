// Formatação de VALOR que o usuário lê — moeda, percentual, documento, data e hora.
//
// Fica num lugar só porque cada tela reescrevendo o seu `toLocaleString` é como as horas passam a discordar
// entre telas. Regra da casa: nada de `toLocaleString` solto na tela — data/hora que o usuário lê
// passa por aqui.
export function formatCpf(value: string): string {
	if (!value) return '';
	const digits = value.replace(/\D/g, '').slice(0, 11);
	if (digits.length <= 3) return digits;
	if (digits.length <= 6) return `${digits.slice(0, 3)}.${digits.slice(3)}`;
	if (digits.length <= 9) return `${digits.slice(0, 3)}.${digits.slice(3, 6)}.${digits.slice(6)}`;
	return `${digits.slice(0, 3)}.${digits.slice(3, 6)}.${digits.slice(6, 9)}-${digits.slice(9)}`;
}

export function formatCnpj(value: string): string {
	if (!value) return '';
	const chars = value.replace(/[^A-Z0-9]/gi, '').toUpperCase().slice(0, 14);
	if (chars.length <= 2) return chars;
	if (chars.length <= 5) return `${chars.slice(0, 2)}.${chars.slice(2)}`;
	if (chars.length <= 8) return `${chars.slice(0, 2)}.${chars.slice(2, 5)}.${chars.slice(5)}`;
	if (chars.length <= 12) return `${chars.slice(0, 2)}.${chars.slice(2, 5)}.${chars.slice(5, 8)}/${chars.slice(8)}`;
	return `${chars.slice(0, 2)}.${chars.slice(2, 5)}.${chars.slice(5, 8)}/${chars.slice(8, 12)}-${chars.slice(12)}`;
}

export function formatCurrency(value: number) {
	return new Intl.NumberFormat('pt-BR', {
		style: 'currency',
		currency: 'BRL',
		minimumFractionDigits: 2,
	}).format(value);
}

export function formatPercent(value: number) {
	return `${value.toFixed(2).replace('.', ',')}%`;
}

/**
 * Fuso de exibição. Sem ele o `Intl` usa o fuso da MÁQUINA de quem abre a tela — o que
 * já mostrou horas diferentes para o mesmo registro conforme o computador. Data/hora que o usuário lê
 * passa por estes formatadores; nada de `toLocaleString` solto pela tela.
 */
export const TZ_BRASILIA = 'America/Sao_Paulo';

/** Valor "só data" (yyyy-MM-dd) — `new Date` interpreta como meia-noite UTC. */
const SOMENTE_DATA = /^\d{4}-\d{2}-\d{2}$/;

export function formatDateTime(value?: string | null) {
	if (!value) {
		return '-';
	}

	return new Intl.DateTimeFormat('pt-BR', {
		timeZone: TZ_BRASILIA,
		dateStyle: 'short',
		timeStyle: 'short',
	}).format(new Date(value));
}

export function formatDate(value?: string | null) {
	if (!value) {
		return '-';
	}

	// "2026-07-31" é meia-noite UTC: convertido para Brasília (-3) viraria 30/07. Data pura não tem
	// fuso — formata em UTC para devolver exatamente o dia que veio.
	const timeZone = SOMENTE_DATA.test(value) ? 'UTC' : TZ_BRASILIA;

	// pt-BR short == dd/MM/yyyy
	return new Intl.DateTimeFormat('pt-BR', {
		timeZone,
		dateStyle: 'short',
	}).format(new Date(value));
}

/**
 * Dia que o usuário ESCOLHEU, gravado como meia-noite UTC (hoje: a data de pagamento do lote de
 * comissão). Não é instante: passar por `formatDateTime` mostra "21:00 do dia anterior" em Brasília —
 * uma hora que não existe, num dia que não é o informado. Corta o instante e devolve o dia como veio.
 *
 * ⚠️ Só para campo alimentado por seletor de DIA. Carimbo de servidor (`createdAtUtc`,
 * `processadoAtUtc`, `conciliadoAtUtc`) é instante de verdade e continua no `formatDateTime`.
 */
export function formatDataPura(value?: string | null) {
	return formatDate(value?.slice(0, 10));
}

/** Hora "HH:mm" em Brasília. */
export function formatTime(value?: string | null) {
	if (!value) {
		return '-';
	}

	return new Intl.DateTimeFormat('pt-BR', {
		timeZone: TZ_BRASILIA,
		hour: '2-digit',
		minute: '2-digit',
	}).format(new Date(value));
}

/**
 * Dia civil em Brasília, "yyyy-MM-dd" — para agrupar e comparar por dia ("Hoje"/"Ontem"). Com
 * `getDate()` o dia sairia do fuso da máquina, e aí o cabeçalho "Hoje" discordaria da hora ao lado.
 * `en-CA` é o atalho conhecido para a saída no formato ISO.
 */
export function diaBrasilia(value: string | Date): string {
	return new Intl.DateTimeFormat('en-CA', {
		timeZone: TZ_BRASILIA,
		year: 'numeric',
		month: '2-digit',
		day: '2-digit',
	}).format(new Date(value));
}

/**
 * HOJE no fuso de QUEM ABRE A TELA, "yyyy-MM-dd" — o valor que se põe num `<input type="date">` de
 * formulário novo.
 *
 * ⛔ Não use `new Date().toISOString().slice(0, 10)` para isso: o `toISOString` devolve o dia em
 * **UTC**, que a partir das 21h de Brasília já é o dia SEGUINTE. O campo nascia preenchido com
 * amanhã e, salvo sem que ninguém reparasse, gravava a data errada.
 *
 * ⚠️ **E também não use `diaBrasilia(new Date())`**, que é a correção que parece óbvia depois do
 * parágrafo acima: ela conserta o usuário em Brasília e quebra o de qualquer outro fuso — em Lisboa,
 * às 00h30, o campo nasceria com ONTEM. Os dois são o mesmo erro, com fusos diferentes.
 *
 * A distinção que sustenta as duas funções:
 *
 * - `diaBrasilia(valor)` é para **INSTANTE** (um `createdAt`, a hora de uma mensagem). Ali o fuso da
 *   empresa é o certo: dois usuários precisam concordar sobre que horas o registro aconteceu, e o
 *   fuso da máquina de cada um faria o mesmo evento ter horas diferentes.
 * - `hojeLocal()` é para **DATA PURA** que a pessoa vai conferir e salvar. "Que dia é hoje" só tem
 *   uma resposta útil: a do calendário de quem está digitando.
 *
 * ⛔ E não se guarda offset junto de uma data pura. Dia civil não tem fuso — um apontamento do dia 9
 * é do dia 9 em qualquer lugar do mundo, como um aniversário. Carimbar offset transforma a data num
 * instante e obriga todo consumidor a reconverter, que é exatamente a classe de bug que isto fecha.
 * A coluna `DATE` / `NaiveDate` já está certa; o que estava errado era só a origem do valor.
 *
 * Getters locais e não `Intl`: são eles que dão o dia do fuso do navegador, sem tabela de fusos.
 */
export function hojeLocal(): string {
	const agora = new Date();
	const mes = String(agora.getMonth() + 1).padStart(2, '0');
	const dia = String(agora.getDate()).padStart(2, '0');
	return `${agora.getFullYear()}-${mes}-${dia}`;
}

/**
 * Competência do mês corrente, "yyyy-MM", no fuso de quem abre a tela. Mesmo motivo do `hojeLocal`:
 * às 21h do ÚLTIMO dia do mês, o UTC já virou o mês seguinte e a competência saía adiantada.
 */
export function competenciaLocal(): string {
	return hojeLocal().slice(0, 7);
}

/** Competência "yyyy-MM" -> "MM-yyyy" (mantém o valor original se não bater o formato). */
export function formatCompetencia(value?: string | null) {
	if (!value) {
		return '-';
	}
	const match = /^(\d{4})-(\d{2})$/.exec(value);
	return match ? `${match[2]}-${match[1]}` : value;
}

/** Período do lote de pagamento: aceita competência "yyyy-MM" e semana ISO "yyyy-Www". */
export function formatPeriodoLote(value?: string | null) {
	const semana = formatWeekRange(value);
	return semana ? `Semana ${value?.slice(6)} • ${semana}` : formatCompetencia(value);
}

/**
 * Semana ISO-8601 "yyyy-Www" -> "dd/MM/yyyy – dd/MM/yyyy" (segunda a domingo).
 * Mesma base do filtro semanal (backend ISOWeek). Retorna '' se o formato não bater.
 */
export function formatWeekRange(value?: string | null) {
	if (!value) {
		return '';
	}
	const match = /^(\d{4})-W(\d{2})$/.exec(value);
	if (!match) {
		return '';
	}
	const year = Number(match[1]);
	const week = Number(match[2]);
	if (week < 1 || week > 53) {
		return '';
	}
	// Segunda-feira da semana ISO: âncora no 4 de janeiro (sempre na semana 1), tudo em UTC.
	const jan4 = new Date(Date.UTC(year, 0, 4));
	const monday = new Date(jan4);
	monday.setUTCDate(jan4.getUTCDate() - ((jan4.getUTCDay() + 6) % 7) + (week - 1) * 7);
	const sunday = new Date(monday);
	sunday.setUTCDate(monday.getUTCDate() + 6);
	const fmt = (date: Date) =>
		new Intl.DateTimeFormat('pt-BR', { timeZone: 'UTC', day: '2-digit', month: '2-digit', year: 'numeric' }).format(date);
	return `${fmt(monday)} – ${fmt(sunday)}`;
}
